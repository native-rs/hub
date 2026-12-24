//! Lookup a release authority, not a component installer. All source routes are
//! derived from fixed component identities and the registered exact version.
//! No token or manifest-provided URL is used. Network work is one-shot on a
//! separate worker per supported component, never the GPUI renderer.
use native_binding_release::{
    Component, MAX_BUNDLE, MAX_MANIFEST, MAX_METADATA, PublicMetadata, VerifiedRelease,
};
use serde::Deserialize;
use std::{
    io::{self, Read},
    path::PathBuf,
    sync::mpsc::{self, Receiver, TryRecvError},
    time::{Duration, Instant},
};

const LOOKUP_BUDGET: Duration = Duration::from_secs(12);

#[derive(Deserialize)]
struct ReleaseAssets {
    assets: Vec<AssetId>,
}
#[derive(Deserialize)]
struct AssetId {
    id: u64,
    name: String,
}

fn select_proof_assets(bytes: &[u8]) -> io::Result<Option<[u64; 2]>> {
    if bytes.len() > MAX_METADATA {
        return Err(invalid());
    }
    let release: ReleaseAssets = serde_json::from_slice(bytes).map_err(|_| invalid())?;
    let unique = |name| -> io::Result<Option<u64>> {
        let mut rows = release.assets.iter().filter(|a| a.name == name);
        let id = rows.next().map(|a| a.id);
        if id == Some(0) || rows.next().is_some() {
            return Err(invalid());
        }
        Ok(id)
    };
    match (
        unique("native.binding-release.v1.json")?,
        unique("native.binding-release.v1.sigstore.json")?,
    ) {
        (None, None) => Ok(None),
        (Some(a), Some(b)) if a != b => Ok(Some([a, b])),
        _ => Err(invalid()),
    }
}

fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

#[derive(Clone, Debug)]
struct Routes {
    base: String,
    release: String,
    tag_ref: String,
    downloads: String,
}
fn routes(component: Component, version: &str) -> io::Result<Routes> {
    if version.len() > 32 || crate::packages::number(version).is_none() {
        return Err(invalid());
    }
    let base = format!("https://api.github.com/repos/{}", component.repository());
    Ok(Routes {
        release: format!("{base}/releases/tags/v{version}"),
        tag_ref: format!("{base}/git/ref/tags/v{version}"),
        downloads: format!(
            "https://github.com/{}/releases/download/v{version}",
            component.repository()
        ),
        base,
    })
}

struct Budget(Instant);
impl Budget {
    fn new() -> Self {
        Self(Instant::now())
    }
    fn remaining(&self) -> io::Result<Duration> {
        LOOKUP_BUDGET
            .checked_sub(self.0.elapsed())
            .filter(|t| !t.is_zero())
            .ok_or_else(|| io::ErrorKind::TimedOut.into())
    }
    fn agent(&self) -> io::Result<ureq::Agent> {
        let remaining = self.remaining()?;
        let proxy = std::env::var("HTTPS_PROXY")
            .or_else(|_| std::env::var("https_proxy"))
            .ok()
            .and_then(|url| ureq::Proxy::new(&url).ok())
            .or_else(ureq::Proxy::try_from_env);
        Ok(ureq::Agent::config_builder()
            .proxy(proxy)
            .tls_config(
                ureq::tls::TlsConfig::builder()
                    .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                    .build(),
            )
            .https_only(true)
            .max_redirects(0)
            .http_status_as_error(false)
            .timeout_global(Some(remaining))
            .timeout_connect(Some(remaining.min(Duration::from_secs(3))))
            .timeout_per_read(Some(remaining.min(Duration::from_secs(3))))
            .build()
            .into())
    }
    fn get(&self, url: &str, limit: usize, asset: bool) -> io::Result<Vec<u8>> {
        let agent = self.agent()?;
        let reply = agent
            .get(url)
            .header("User-Agent", "native-hub")
            .header(
                "Accept",
                if asset {
                    "application/octet-stream"
                } else {
                    "application/vnd.github+json"
                },
            )
            .call()
            .map_err(io::Error::other)?;
        let reply = if reply.status().is_redirection() && asset {
            let location = reply
                .headers()
                .get("location")
                .and_then(|h| h.to_str().ok())
                .filter(|s| crate::releases::allowed_redirect(s))
                .ok_or_else(invalid)?
                .to_owned();
            // The original request carried no auth, and an asset redirect must
            // match the fixed GitHub asset hosts. No JSON redirect is accepted.
            self.agent()?
                .get(&location)
                .header("User-Agent", "native-hub")
                .call()
                .map_err(io::Error::other)?
        } else {
            reply
        };
        if reply.status().as_u16() != 200 {
            return Err(io::Error::other("Public release proof unavailable"));
        }
        let mut bytes = Vec::new();
        reply
            .into_body()
            .into_reader()
            .take(limit as u64 + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() > limit {
            return Err(invalid());
        }
        self.remaining()?;
        Ok(bytes)
    }
}

fn fetch(component: Component, version: &str) -> io::Result<Option<VerifiedRelease>> {
    if !native_binding_release::provisioned() {
        // No production trust anchor yet: do not make a single network request.
        return Ok(None);
    }
    let route = routes(component, version)?;
    let budget = Budget::new();
    let release = budget.get(&route.release, MAX_METADATA, false)?;
    let Some(_asset_ids) = select_proof_assets(&release)? else {
        return Ok(None);
    };
    let repository = budget.get(&route.base, MAX_METADATA, false)?;
    let tag_ref = budget.get(&route.tag_ref, MAX_METADATA, false)?;
    // Download the small sidecars directly from their fixed canonical
    // public release URLs; spend REST quota only on fresh identity metadata.
    // The verifier still checks the exact distinct asset IDs, uploaded state,
    // canonical URLs, byte sizes and SHA-256 from the release response.
    let get_asset = |name, cap| budget.get(&format!("{}/{name}", route.downloads), cap, true);
    let manifest = get_asset("native.binding-release.v1.json", MAX_MANIFEST)?;
    let bundle = get_asset("native.binding-release.v1.sigstore.json", MAX_BUNDLE)?;
    let verified = native_binding_release::verify_release(
        component,
        version,
        PublicMetadata {
            repository: &repository,
            release: &release,
            tag_ref: &tag_ref,
        },
        &manifest,
        &bundle,
    )
    .map_err(|_| invalid())?;
    budget.remaining()?;
    Ok(Some(verified))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Request {
    pub id: String,
    pub executable: PathBuf,
    pub version: String,
    pub enabled: bool,
}

impl Request {
    fn component(&self) -> Option<Component> {
        match self.id.as_str() {
            "native.clip" => Some(Component::Clip),
            "native.srez" => Some(Component::Srez),
            _ => None,
        }
    }

    fn same_installation(&self, other: &Self) -> bool {
        self.id == other.id && self.executable == other.executable && self.version == other.version
    }
}
struct Work {
    request: Request,
    desired: Option<bool>,
    invalidated: bool,
    started: Instant,
    result: Receiver<io::Result<Option<VerifiedRelease>>>,
}

/// At most one bounded fetch per known owner. Repeated clicks for the same
/// exact installation update the desired state, not the number of threads.
/// A later change of installation cancels the pending authority application.
/// No persisted trust/cache; no live IPC runs in the network thread.
#[derive(Default)]
pub(crate) struct Pending {
    work: Vec<Work>,
}
impl Pending {
    pub fn busy(&self) -> bool {
        self.work.iter().any(|w| w.desired.is_some())
    }

    /// Installation/removal or identity change invalidates this lookup
    /// permanently, even if a subsequent installation has the same path
    /// and version. Keep its worker slot until completion, not its result.
    pub fn cancel(&mut self, id: &str) {
        if let Some(w) = self.work.iter_mut().find(|w| w.request.id == id) {
            w.desired = None;
            w.invalidated = true;
        }
    }

    /// Another explicit click may retarget an otherwise still-valid lookup.
    /// Clear the old choice first so a failed new marker write cannot apply it.
    pub fn supersede_choice(&mut self, id: &str) {
        if let Some(w) = self.work.iter_mut().find(|w| w.request.id == id) {
            w.desired = None;
        }
    }

    // True means a fresh proof is being checked for this explicit link action.
    // False means no active signer; retain the old link-only behavior.
    pub fn start(&mut self, request: Request) -> io::Result<bool> {
        self.start_if_provisioned(request, native_binding_release::provisioned())
    }
    fn start_if_provisioned(&mut self, request: Request, provisioned: bool) -> io::Result<bool> {
        if !provisioned {
            return Ok(false);
        }
        let component = request.component().ok_or_else(invalid)?;
        routes(component, &request.version)?;
        if self.retarget(&request)? {
            return Ok(true);
        }
        let version = request.version.clone();
        let (send, result) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("binding-release-proof".into())
            .spawn(move || {
                let _ = send.send(fetch(component, &version));
            })?;
        let desired = Some(request.enabled);
        self.work.push(Work {
            request,
            desired,
            invalidated: false,
            started: Instant::now(),
            result,
        });
        Ok(true)
    }

    fn retarget(&mut self, request: &Request) -> io::Result<bool> {
        if let Some(w) = self.work.iter_mut().find(|w| w.request.id == request.id) {
            if w.invalidated || w.started.elapsed() >= LOOKUP_BUDGET || !request.same_installation(&w.request) {
                w.desired = None;
                w.invalidated = true;
                return Err(io::ErrorKind::WouldBlock.into());
            }
            w.desired = Some(request.enabled);
            return Ok(true);
        }
        Ok(false)
    }

    /// The caller processes a result on its serialized command worker, after
    /// checking that the current desired state and exact installed identity
    /// still match. If an install replaced the app, the result must not apply.
    pub fn poll(&mut self) -> Option<(Request, io::Result<Option<VerifiedRelease>>)> {
        let mut i = 0;
        while i < self.work.len() {
            let result = match self.work[i].result.try_recv() {
                Ok(result) if self.work[i].started.elapsed() < LOOKUP_BUDGET => result,
                Ok(_) => Err(io::ErrorKind::TimedOut.into()),
                Err(TryRecvError::Disconnected) => Err(io::ErrorKind::BrokenPipe.into()),
                Err(TryRecvError::Empty) if self.work[i].started.elapsed() < LOOKUP_BUDGET => {
                    i += 1;
                    continue;
                }
                // Expire the request but retain the worker slot until it
                // finishes, so an unavailable network cannot create unlimited
                // threads through repeated clicks. A late result has no effect.
                Err(TryRecvError::Empty) => {
                    let w = &mut self.work[i];
                    w.invalidated = true;
                    if let Some(enabled) = w.desired.take() {
                        let mut request = w.request.clone();
                        request.enabled = enabled;
                        return Some((request, Err(io::ErrorKind::TimedOut.into())));
                    }
                    i += 1;
                    continue;
                }
            };
            let mut work = self.work.swap_remove(i);
            if let Some(enabled) = work.desired {
                work.request.enabled = enabled;
                return Some((work.request, result));
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_known_exact_version_routes() {
        let r = routes(Component::Clip, "0.9.10").unwrap();
        assert_eq!(
            r.release,
            "https://api.github.com/repos/native-rs/clip/releases/tags/v0.9.10"
        );
        assert_eq!(
            r.tag_ref,
            "https://api.github.com/repos/native-rs/clip/git/ref/tags/v0.9.10"
        );
        assert_eq!(
            r.downloads,
            "https://github.com/native-rs/clip/releases/download/v0.9.10"
        );
        for bad in [
            "../0.9.10",
            "0.9.10-pre",
            "0.9.10?evil",
            "v0.9.10",
            "0.09.10",
        ] {
            assert!(routes(Component::Clip, bad).is_err());
        }
    }

    #[test]
    fn separate_unique_manifest_and_bundle_or_neither() {
        let asset = |name, id| json!({"id":id,"name":name});
        let m = asset("native.binding-release.v1.json", 7);
        let b = asset("native.binding-release.v1.sigstore.json", 8);
        let valid = json!({"assets":[asset("Clip-Preview-Setup-0.9.10-x64.exe", 2),m,b]});
        assert_eq!(
            select_proof_assets(&serde_json::to_vec(&valid).unwrap()).unwrap(),
            Some([7, 8])
        );
        assert_eq!(select_proof_assets(br#"{"assets":[]}"#).unwrap(), None);
        for rows in [
            vec![m.clone()],
            vec![b.clone()],
            vec![m.clone(), m.clone(), b.clone()],
            vec![
                m.clone(),
                asset("native.binding-release.v1.sigstore.json", 7),
            ],
        ] {
            assert!(
                select_proof_assets(&serde_json::to_vec(&json!({"assets":rows})).unwrap()).is_err()
            );
        }
    }

    #[test]
    fn unprovisioned_means_no_network_and_no_worker() {
        let mut p = Pending::default();
        let r = Request {
            id: "native.clip".into(),
            executable: PathBuf::from("Buffer.exe"),
            version: "0.9.10".into(),
            enabled: true,
        };
        assert!(!p.start_if_provisioned(r.clone(), false).unwrap());
        assert!(!p.busy());
        assert!(p.poll().is_none());
        let mut foreign = r;
        foreign.id = "native.other".into();
        assert_eq!(p.start_if_provisioned(foreign, true).unwrap_err().kind(), io::ErrorKind::InvalidData);
        assert!(p.work.is_empty());
    }

    fn fixture_req() -> Request {
        Request {
            id: "native.clip".into(),
            executable: PathBuf::from("Buffer.exe"),
            version: "0.9.10".into(),
            enabled: true,
        }
    }
    fn pending_fixture(
        started: Instant,
    ) -> (
        Pending,
        mpsc::SyncSender<io::Result<Option<VerifiedRelease>>>,
    ) {
        let (send, result) = mpsc::sync_channel(1);
        let mut pending = Pending::default();
        pending.work.push(Work {
            request: fixture_req(),
            desired: Some(true),
            invalidated: false,
            started,
            result,
        });
        (pending, send)
    }

    #[test]
    fn repeat_click_coalesces_to_latest_explicit_choice_without_new_worker() {
        let (mut pending, send) = pending_fixture(Instant::now());
        let mut next = fixture_req();
        next.enabled = false;
        pending.supersede_choice("native.clip");
        assert!(pending.retarget(&next).unwrap());
        assert_eq!(pending.work.len(), 1);
        send.send(Ok(None)).unwrap();
        let (r, proof) = pending.poll().unwrap();
        assert_eq!(r, next);
        assert!(proof.unwrap().is_none());
        assert!(!pending.busy());
    }

    #[test]
    fn moved_or_replaced_install_cancel_pending_not_send_stale_authority() {
        let (mut pending, send) = pending_fixture(Instant::now());
        let mut n = fixture_req();
        n.executable = PathBuf::from("elsewhere/Buffer.exe");
        assert_eq!(
            pending.retarget(&n).unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        assert!(!pending.busy());
        send.send(Ok(None)).unwrap();
        assert!(pending.poll().is_none());
        assert!(pending.work.is_empty());
    }

    #[test]
    fn expired_request_reports_once_and_retains_worker_slot_until_exit() {
        let (mut pending, send) =
            pending_fixture(Instant::now() - LOOKUP_BUDGET - Duration::from_millis(1));
        let (_, reply) = pending.poll().unwrap();
        assert_eq!(reply.err().unwrap().kind(), io::ErrorKind::TimedOut);
        assert_eq!(pending.work.len(), 1);
        assert!(!pending.busy());
        assert!(pending.poll().is_none());
        assert!(pending.retarget(&fixture_req()).is_err());
        send.send(Ok(None)).unwrap();
        assert!(pending.poll().is_none());
        assert!(pending.work.is_empty());
    }

    #[test]
    fn ready_but_expired_or_cancelled_reply_never_used() {
        let (mut pending, send) =
            pending_fixture(Instant::now() - LOOKUP_BUDGET - Duration::from_millis(1));
        send.send(Ok(None)).unwrap();
        let (_, reply) = pending.poll().unwrap();
        assert_eq!(reply.err().unwrap().kind(), io::ErrorKind::TimedOut);
        let (mut pending, send) = pending_fixture(Instant::now());
        pending.cancel("native.clip");
        // Even a same-path/same-version reinstall and a new explicit click
        // cannot revive a pre-install authority check.
        pending.supersede_choice("native.clip");
        assert_eq!(pending.retarget(&fixture_req()).unwrap_err().kind(), io::ErrorKind::WouldBlock);
        assert!(!pending.busy());
        send.send(Ok(None)).unwrap();
        assert!(pending.poll().is_none());
        assert!(pending.work.is_empty());
    }
}
