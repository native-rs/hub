//! GitHub is the release authority. Never use a URL or hash supplied by the UI.
use crate::packages::number;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    io::{Read, Write},
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

pub type Result<T> = std::result::Result<T, &'static str>;
pub const STOP: &str = "Загрузка отменена";
const OFFLINE: &str = "Нет соединения с GitHub";
const UNVERIFIED: &str = "Нет проверяемого пакета для этой версии";
const MAX_META: u64 = 4 * 1024 * 1024;
const MAX_SIZE: u64 = 512 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Channel {
    Stable,
    Preview,
    Rebuilt,
    Legacy,
    LegacyPack,
}
impl Channel {
    // A clean install uses the full current Path distribution. Its companion
    // installers in the same repository are still independently versioned.
    pub(crate) fn for_fresh_install(id: &str) -> Self {
        match id {
            "native.path" => Self::Rebuilt,
            "native.shell" => Self::Stable,
            _ => Self::Preview,
        }
    }
    // Both selectors resolve the same full Path installer. The old registration
    // needs a separate, interactive installation rather than a silent upgrade.
    pub(crate) fn for_installed_path(current_layout: bool) -> Self {
        if current_layout { Self::Rebuilt } else { Self::Legacy }
    }
}

// Only offer an explicit switch away from a recognised old installation.
pub(crate) fn path_switch_allowed(old: &str, old_is_full: bool, candidate: &str) -> bool {
    !old_is_full && number(old).zip(number(candidate)).is_some_and(|(old, full)| full > old)
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Target {
    pub id: String,
    pub version: String,
    pub channel: Channel,
}
impl Target {
    pub fn repo(&self) -> Result<&str> {
        match self.id.as_str() {
            "native.path" | "native.flow" | "native.pack" | "native.srez" | "native.clip"
            | "native.run" | "native.shell" | "native.hub" => Ok(&self.id[7..]),
            "native.peek" | "native.find" | "native.disk" => Ok("path"),
            _ => Err("Неизвестный компонент"),
        }
    }
    fn name(&self, v: &str) -> Result<String> {
        use Channel::*;
        Ok(match (self.repo()?, self.channel) {
            ("path", Preview) => {
                let app = match self.id.as_str() {
                    "native.peek" => "Peek",
                    "native.find" => "Find",
                    "native.disk" => "Disk",
                    _ => return Err(UNVERIFIED),
                };
                format!("{app}-Preview-Setup-{v}-x64.exe")
            }
            ("path", Rebuilt | Legacy) if self.id == "native.path" => {
                format!("Path-Rebuilt-Preview-Setup-{v}.exe")
            }
            ("run", Preview) => format!("Run-Preview-Setup-{v}-x64.exe"),
            ("pack", Preview | LegacyPack) => format!("Pack-Preview-Setup-{v}-x64.exe"),
            ("srez", Preview) => format!("Srez-Preview-Setup-{v}-x64.exe"),
            ("clip", Preview) => format!("Clip-Preview-Setup-{v}-x64.exe"),
            ("flow", Preview) => format!("Flow-Preview-Setup-{v}-x64.exe"),
            ("flow", Stable) => format!("Flow-Setup-{v}-x64.exe"),
            ("pack", Stable) => format!("Pack-Setup-{v}-x64.exe"),
            ("clip", Stable) => format!("Clip-Setup-{v}.exe"),
            ("srez", Stable) => format!("SrezSetup-{v}-x64.exe"),
            ("run", Stable) => format!("Run-Setup-{v}-x64.exe"),
            ("shell", Stable) => format!("ShellSetup-{v}-x64.exe"),
            ("hub", Stable) => format!("Hub-Setup-{v}-x64.exe"),
            ("hub", Preview) => format!("Hub-Preview-Setup-{v}-x64.exe"),
            _ => return Err(UNVERIFIED),
        })
    }
}
#[derive(Deserialize)]
struct Release {
    draft: bool,
    prerelease: bool,
    tag_name: String,
    assets: Vec<Asset>,
}
#[derive(Deserialize)]
struct Asset {
    name: String,
    id: u64,
    state: String,
    size: u64,
    digest: Option<String>,
}
#[derive(Clone, Debug, Serialize)]
pub struct Offer {
    #[serde(skip)]
    pub target: Target,
    #[serde(skip)]
    asset: u64,
    pub version: String,
    pub size: u64,
    pub migration: bool,
    pub fresh: bool,
    #[serde(skip)]
    pub sha256: String,
    #[serde(skip)]
    pub name: String,
}

#[cfg(all(test, windows))]
pub(crate) fn test_pack_offer(target: Target) -> Offer {
    Offer {
        target,
        version: "0.3.3".into(),
        asset: 1,
        size: 10,
        sha256: "0".repeat(64),
        name: "Pack-Preview-Setup-0.3.3-x64.exe".into(),
        migration: false,
        fresh: false,
    }
}
fn select(t: &Target, source: impl Read) -> Result<Option<Offer>> {
    let installed = number(&t.version).ok_or("Неизвестная версия")?;
    let mut raw = vec![];
    source
        .take(MAX_META + 1)
        .read_to_end(&mut raw)
        .map_err(|_| OFFLINE)?;
    if raw.len() as u64 > MAX_META {
        return Err("Слишком большой ответ GitHub");
    }
    let releases: Vec<Release> =
        serde_json::from_slice(&raw).map_err(|_| "Неверный ответ GitHub")?;
    let mut compatible = false;
    let mut best = None;
    let mut highest = installed;
    let mut incomplete = false;
    for r in releases {
        if r.draft || (r.prerelease && matches!(t.channel, Channel::Stable | Channel::LegacyPack)) {
            continue;
        }
        // Peek, Find and Disk have independent versions in the old shared release.
        let tools = matches!(t.id.as_str(), "native.peek" | "native.find" | "native.disk")
            && t.channel == Channel::Preview;
        let tag = if tools && r.tag_name != "v0.3.5" {
            r.tag_name.strip_prefix("light-v")
        } else {
            r.tag_name.strip_prefix('v')
        };
        let Some(tag) = tag.filter(|tag| number(tag).is_some()) else { continue };
        let v = if tools {
            let prefix = t.name("")?.trim_end_matches("-x64.exe").to_owned();
            let mut versions = r.assets.iter().filter_map(|a| {
                a.name.strip_prefix(&prefix)?.strip_suffix("-x64.exe").filter(|v| number(v).is_some())
            });
            let Some(v) = versions.next() else { continue };
            if versions.next().is_some() { return Err(UNVERIFIED); }
            v.to_owned()
        } else {
            tag.to_owned()
        };
        let Some(parts) = number(&v) else { continue };
        // 0.3.2 is the first regular release of the SDK Pack installer whose
        // registration and install path are separate from Pack 0.1.0 (Inno).
        if t.channel == Channel::LegacyPack && parts < [0, 3, 2] {
            continue;
        }
        let name = t.name(&v)?;
        let mut assets = r.assets.into_iter().filter(|a| a.name == name);
        let Some(a) = assets.next() else { continue };
        compatible = true;
        if parts <= highest {
            continue;
        }
        highest = parts;
        best = None;
        incomplete = true;
        if assets.next().is_some()
            || a.id == 0
            || a.state != "uploaded"
            || !(1..=MAX_SIZE).contains(&a.size)
        {
            continue;
        }
        let Some(digest) = a
            .digest
            .as_deref()
            .and_then(|s| s.strip_prefix("sha256:"))
            .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        else {
            continue;
        };
        best = Some(Offer {
            target: t.clone(),
            version: v,
            asset: a.id,
            size: a.size,
            sha256: digest.to_ascii_lowercase(),
            name,
            migration: matches!(t.channel, Channel::Legacy | Channel::LegacyPack),
            fresh: t.version == "0.0.0",
        });
        incomplete = false;
    }
    if incomplete {
        return Err(UNVERIFIED);
    }
    if !compatible {
        return Err(if t.id == "native.path" {
            "На GitHub нет совместимого установщика Path"
        } else if t.id == "native.shell" {
            "Стабильный установщик Shell пока недоступен"
        } else {
            "Совместимый установщик не найден"
        });
    }
    Ok(best)
}

pub(crate) fn allowed_redirect(s: &str) -> bool {
    let Ok(uri) = s.parse::<ureq::http::Uri>() else {
        return false;
    };
    uri.scheme_str() == Some("https")
        && matches!(
            uri.authority().map(|a| a.as_str()),
            Some(
                "release-assets.githubusercontent.com"
                    | "objects.githubusercontent.com"
                    | "github-releases.githubusercontent.com"
            )
        )
}
pub fn blocks_remaining_checks(message: &str) -> bool {
    matches!(
        message,
        OFFLINE | "Лимит GitHub. Повтори позже"
    )
}
pub struct Client {
    // All four lightweight apps share the same feed. Cache only for a single check.
    feeds: std::cell::RefCell<std::collections::BTreeMap<String, Vec<u8>>>,
}
impl Client {
    pub fn new() -> Self {
        Self { feeds: Default::default() }
    }
    fn request(&self, t: &Target, asset: Option<u64>) -> Result<impl Read> {
        let endpoint = format!(
            "https://api.github.com/repos/native-rs/{}/releases",
            t.repo()?
        );
        let (url, accept, limit) = match asset {
            Some(id) => (
                format!("{endpoint}/assets/{id}"),
                "application/octet-stream",
                300,
            ),
            None => (
                format!("{endpoint}?per_page=100"),
                "application/vnd.github+json",
                16,
            ),
        };
        let proxy = std::env::var("HTTPS_PROXY")
            .or_else(|_| std::env::var("https_proxy"))
            .ok()
            .and_then(|url| ureq::Proxy::new(&url).ok())
            .or_else(ureq::Proxy::try_from_env);
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .proxy(proxy)
            .tls_config(
                ureq::tls::TlsConfig::builder()
                    .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                    .build(),
            )
            .https_only(true)
            .max_redirects(0)
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(limit)))
            .timeout_connect(Some(Duration::from_secs(8)))
            .timeout_per_read(Some(Duration::from_secs(12)))
            .build()
            .into();
        let req = agent
            .get(&url)
            .header("User-Agent", "native-hub")
            .header("Accept", accept);
        let mut reply = req.call().map_err(|_| OFFLINE)?;
        if asset.is_some() && reply.status().is_redirection() {
            let location = reply
                .headers()
                .get("location")
                .and_then(|h| h.to_str().ok())
                .filter(|s| allowed_redirect(s))
                .ok_or("Неподдерживаемый адрес загрузки")?;
            // Fresh request: credentials are never forwarded to the download host.
            reply = agent
                .get(location)
                .header("User-Agent", "native-hub")
                .call()
                .map_err(|_| OFFLINE)?;
        }
        match reply.status().as_u16() {
            200 => Ok(reply.into_body().into_reader()),
            401 => Err("GitHub отклонил запрос к публичному выпуску"),
            429 => Err("Лимит GitHub. Повтори позже"),
            403 if reply
                .headers()
                .get("x-ratelimit-remaining")
                .is_some_and(|v| v == "0") =>
            {
                Err("Лимит GitHub. Повтори позже")
            }
            403 | 404 => Err("Выпуск недоступен на GitHub"),
            _ => Err("GitHub не вернул данные"),
        }
    }
    pub fn check(&self, t: &Target) -> Result<Option<Offer>> {
        let repo = t.repo()?;
        let mut feeds = self.feeds.borrow_mut();
        if !feeds.contains_key(repo) {
            let mut bytes = Vec::new();
            self.request(t, None)?.take(MAX_META + 1).read_to_end(&mut bytes).map_err(|_| OFFLINE)?;
            if bytes.len() as u64 > MAX_META {
                return Err("Слишком большой ответ GitHub");
            }
            feeds.insert(repo.to_owned(), bytes);
        }
        select(t, feeds[repo].as_slice())
    }
    pub fn download(
        &self,
        o: &Offer,
        dir: &Path,
        cancel: &AtomicBool,
        progress: impl FnMut(u8),
    ) -> Result<Ready> {
        let stream = self.request(&o.target, Some(o.asset))?;
        stage(o, stream, dir, cancel, progress)
    }
}

pub struct Ready {
    pub offer: Offer,
    pub dir: tempfile::TempDir,
}
fn stage(
    o: &Offer,
    mut reader: impl Read,
    dir: &Path,
    cancel: &AtomicBool,
    mut progress: impl FnMut(u8),
) -> Result<Ready> {
    let disk = "Не удалось записать файл";
    let tmp = tempfile::Builder::new()
        .prefix("native-hub-")
        .tempdir_in(dir)
        .map_err(|_| disk)?;
    let mut out = std::fs::File::create_new(tmp.path().join(&o.name)).map_err(|_| disk)?;
    let mut hash = Sha256::new();
    let mut n = 0u64;
    let mut last = 0;
    let mut buf = [0u8; 65536];
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(STOP);
        }
        let count = reader.read(&mut buf).map_err(|_| "Загрузка прервалась")?;
        if count == 0 {
            break;
        }
        n += count as u64;
        if n > o.size {
            return Err("Неверный размер пакета");
        }
        out.write_all(&buf[..count]).map_err(|_| disk)?;
        hash.update(&buf[..count]);
        let percent = ((n * 100 / o.size).min(99)) as u8;
        if percent != last {
            progress(percent);
            last = percent;
        }
    }
    if n != o.size || format!("{:x}", hash.finalize()) != o.sha256 {
        return Err("Ошибка проверки размера или SHA-256");
    }
    out.sync_all().map_err(|_| disk)?;
    drop(out);
    if cancel.load(Ordering::Relaxed) {
        return Err(STOP);
    }
    Ok(Ready {
        offer: o.clone(),
        dir: tmp,
    })
}

#[cfg(test)]
#[path = "releases/held_companions_qa.rs"]
mod held_companions_qa;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    fn path(channel: Channel) -> Target {
        Target {
            id: "native.path".into(),
            version: "0.3.1".into(),
            channel,
        }
    }
    fn release(t: &Target, v: &str, data: &[u8]) -> Value {
        json!({"tag_name":format!("v{v}"),"draft":false,"prerelease":false,"assets":[{
            "id":123,"name":t.name(v).unwrap(),"state":"uploaded","size":data.len(),
            "digest":format!("sha256:{:x}",Sha256::digest(data))
        }]})
    }
    fn pick(t: &Target, rows: Vec<Value>) -> Result<Option<Offer>> {
        select(t, serde_json::to_vec(&rows).unwrap().as_slice())
    }
    #[test]
    fn pack_inno_migration_only_offers_verified_stable_sdk_installer() {
        let target = Target {
            id: "native.pack".into(),
            version: "0.1.0".into(),
            channel: Channel::LegacyPack,
        };
        let early = release(&target, "0.3.1", b"earlier layout");
        let mut prerelease = release(&target, "0.4.0", b"future preview");
        prerelease["prerelease"] = json!(true);
        let mut wrong_layout = release(&target, "0.3.4", b"wrong installer");
        wrong_layout["assets"][0]["name"] = json!("Pack-Setup-0.3.4-x64.exe");
        let accepted = release(&target, "0.3.3", b"stable SDK");
        let offer = pick(&target, vec![early, prerelease, wrong_layout, accepted]).unwrap().unwrap();
        assert_eq!(offer.name, "Pack-Preview-Setup-0.3.3-x64.exe");
        assert!(offer.migration && !offer.fresh);
    }

    #[test]
    fn shell_only_accepts_the_exact_stable_package() {
        let mut t = Target {
            id: "native.shell".into(),
            channel: Channel::for_fresh_install("native.shell"),
            version: "0.0.0".into(),
        };
        assert_eq!(t.repo(), Ok("shell"));
        assert_eq!(t.channel, Channel::Stable);
        assert_eq!(pick(&t, vec![]).unwrap_err(), "Стабильный установщик Shell пока недоступен");
        let release = release(&t, "0.1.0", b"setup");
        let o = pick(&t, vec![release.clone()]).unwrap().unwrap();
        assert_eq!(o.name, "ShellSetup-0.1.0-x64.exe");
        assert!(o.fresh && !o.migration);
        for (ptr, val) in [
            ("/draft", json!(true)), ("/prerelease", json!(true)),
            ("/tag_name", json!("v0.1.1")),
            ("/assets/0/name", json!("Shell-Preview-Setup-0.1.0-x64.exe")),
            ("/assets/0/digest", Value::Null),
        ] {
            let mut r = release.clone();
            *r.pointer_mut(ptr).unwrap() = val;
            assert!(pick(&t, vec![r]).is_err());
        }
        t.version = o.version;
        assert!(pick(&t, vec![release]).unwrap().is_none());
    }
    #[test]
    fn rebuilt_path_uses_its_own_channel() {
        let t = path(Channel::Legacy);
        let mut r = release(&t, "0.3.52", b"data");
        r["prerelease"] = json!(true);
        let best = pick(&t, vec![release(&t, "0.3.9", b"x"), r.clone()])
            .unwrap()
            .unwrap();
        assert_eq!(best.name, "Path-Rebuilt-Preview-Setup-0.3.52.exe");
        assert!(best.migration);
        assert!(
            !pick(&path(Channel::Rebuilt), vec![r.clone()])
                .unwrap()
                .unwrap()
                .migration
        );
        assert!(pick(&path(Channel::Stable), vec![r.clone()]).is_err());
        r["draft"] = json!(true);
        assert!(pick(&t, vec![r]).is_err());
        assert!(
            pick(&t, vec![release(&t, "0.3.1", b"old")])
                .unwrap()
                .is_none()
        );
    }
    #[test]
    fn stable_does_not_take_a_prerelease() {
        let t = Target { id: "native.flow".into(), ..path(Channel::Stable) };
        let mut pre = release(&t, "0.3.98", b"x");
        pre["prerelease"] = json!(true);
        let found = pick(
            &t,
            vec![pre, release(&t, "0.3.12", b"a"), release(&t, "0.3.8", b"b")],
        )
        .unwrap()
        .unwrap();
        assert_eq!(found.version, "0.3.12");
        for bad in [
            "0.3.+3",
            "01.0.0",
            "1.2.3-beta",
            "1.2.3.4",
            "../1.0.0",
            "1.0",
        ] {
            assert!(number(bad).is_none());
        }
    }
    #[test]
    fn full_asset_identity_is_required() {
        let t = path(Channel::Rebuilt);
        for (field, val) in [
            ("digest", Value::Null),
            ("digest", json!("sha256:00")),
            ("name", json!("Path.exe")),
            ("id", json!(0)),
            ("size", json!(MAX_SIZE + 1)),
            ("state", json!("new")),
        ] {
            let mut r = release(&t, "1.0.0", b"data");
            r["assets"][0][field] = val;
            assert!(pick(&t, vec![r]).is_err(), "{field}");
        }
        let mut duplicate = release(&t, "1.0.0", b"x");
        let cloned = duplicate["assets"][0].clone();
        duplicate["assets"].as_array_mut().unwrap().push(cloned);
        assert!(pick(&t, vec![duplicate]).is_err());
        assert!(select(&t, std::io::repeat(0)).is_err());
        let mut t = t;
        t.id = "native.shift".into();
        assert!(t.repo().is_err());
    }
    #[test]
    fn redirects_are_exact_and_https_only() {
        assert!(allowed_redirect(
            "https://release-assets.githubusercontent.com/a?a=b"
        ));
        for url in [
            "http://objects.githubusercontent.com/x",
            "https://objects.githubusercontent.com.example.org",
            "https://user@release-assets.githubusercontent.com/test",
            "https://release-assets.githubusercontent.com:8888",
            "file:///tmp/x",
            "/relative",
        ] {
            assert!(!allowed_redirect(url))
        }
    }
    #[test]
    fn download_is_staged_and_reverified() {
        let t = path(Channel::Rebuilt);
        let tmp = tempfile::tempdir().unwrap();
        let data = vec![42u8; 180000];
        let o = pick(&t, vec![release(&t, "0.3.52", &data)])
            .unwrap()
            .unwrap();
        let mut seen = vec![];
        let ready = stage(
            &o,
            data.as_slice(),
            tmp.path(),
            &AtomicBool::new(false),
            |p| seen.push(p),
        )
        .unwrap();
        assert!(seen.is_sorted() && seen.len() >= 2);
        let f = ready.dir.path().join(&ready.offer.name);
        assert!(crate::packages::check_file(&f, o.size, &o.sha256).is_ok());
        std::fs::write(&f, vec![43u8; data.len()]).unwrap();
        assert!(crate::packages::check_file(&f, o.size, &o.sha256).is_err());
        drop(ready);
        assert!(!f.exists());
        for corrupt in [
            vec![0; data.len()],
            vec![42; data.len() - 1],
            vec![42; data.len() + 1],
        ] {
            assert!(
                stage(
                    &o,
                    corrupt.as_slice(),
                    tmp.path(),
                    &AtomicBool::new(false),
                    |_| {}
                )
                .is_err()
            );
        }
        let cancel = AtomicBool::new(false);
        assert!(matches!(
            stage(&o, data.as_slice(), tmp.path(), &cancel, |_| cancel
                .store(true, Ordering::Relaxed)),
            Err(STOP)
        ));
        assert_eq!(std::fs::read_dir(tmp.path()).unwrap().count(), 0);
    }
    #[test]
    fn preview_clients_use_their_own_exact_installer_names() {
        for (app, v, expected) in [
            ("flow", "0.3.0", "Flow-Preview-Setup-0.3.0-x64.exe"),
            ("srez", "0.1.16", "Srez-Preview-Setup-0.1.16-x64.exe"),
            ("run", "0.2.0", "Run-Preview-Setup-0.2.0-x64.exe"),
            ("pack", "0.3.0", "Pack-Preview-Setup-0.3.0-x64.exe"),
            ("clip", "0.9.1", "Clip-Preview-Setup-0.9.1-x64.exe"),
        ] {
            let mut t = Target {
                id: format!("native.{app}"),
                version: "0.0.0".into(),
                channel: Channel::Preview,
            };
            assert_eq!(t.name(v).unwrap(), expected);
            let r = release(&t, v, b"example");
            assert!(pick(&t, vec![r.clone()]).unwrap().is_some());
            t.channel = Channel::Stable;
            assert_ne!(t.name(v).unwrap(), expected);
            assert!(pick(&t, vec![r]).is_err());
        }
    }
    #[test]
    fn distinguish_global_errors_from_one_unavailable_release() {
        assert!(blocks_remaining_checks(OFFLINE));
        assert!(!blocks_remaining_checks("Выпуск недоступен на GitHub"));
        assert!(!blocks_remaining_checks(UNVERIFIED));
    }
    #[test]
    fn unrecognised_component_never_uses_network() {
        let t = Target {
            id: "other".into(),
            version: "0.0.0".into(),
            channel: Channel::Preview,
        };
        let client = Client::new();
        assert!(client.check(&t).is_err());
        let o = Offer {
            target: t,
            asset: 0,
            size: 0,
            version: "1".into(),
            migration: false,
            fresh: false,
            name: "".into(),
            sha256: String::new(),
        };
        assert!(
            client
                .download(&o, Path::new("."), &AtomicBool::new(false), |_| {})
                .is_err()
        );
    }
    #[test]
    #[ignore = "uses the GitHub API without credentials"]
    fn probe_release_endpoint() {
        let client = Client::new();
        let target = Target {
            id: "native.hub".into(),
            channel: Channel::Preview,
            version: "0.0.0".into(),
        };
        let offer = client.check(&target).expect("anonymous public feed").expect("preview");
        let temp = tempfile::tempdir().unwrap();
        let ready = client.download(&offer, temp.path(), &AtomicBool::new(false), |_| {})
            .expect("public installer with matching SHA-256");
        assert!(ready.dir.path().join(&offer.name).is_file());
    }

    /// The actual Hub target selector, anonymous redirect + streamed digest for
    /// every installable component; running it after publishing tests public bytes.
    #[test]
    #[ignore = "downloads the complete public Windows cohort without credentials"]
    fn verify_public_cohort_assets() {
        let c = Client::new();
        let dir = tempfile::tempdir().unwrap();
        let mut targets: Vec<_> = crate::packages::ids()
            .into_iter()
            .map(|id| {
                let channel = Channel::for_fresh_install(&id);
                (id, channel)
            })
            .collect();
        targets.extend([Channel::Stable, Channel::Preview].map(|ch| ("native.hub".to_owned(), ch)));
        let expected = targets.len();
        let mut actual = 0;
        for (id, channel) in targets {
            let t = Target { id, channel, version: "0.0.0".into() };
            let o = c.check(&t).unwrap_or_else(|e| panic!("{} feed: {e}", t.id))
                .unwrap_or_else(|| panic!("{}: no public Windows installer", t.id));
            assert!(o.fresh, "{} is not offered for a clean install", t.id);
            if t.id == "native.hub" {
                if let Ok(expected) = std::env::var("EXPECTED_PUBLIC_HUB_VERSION") {
                    assert_eq!(o.version, expected, "public feed did not select the released Hub");
                }
            }
            let f = c.download(&o, dir.path(), &AtomicBool::new(false), |_| {})
                .unwrap_or_else(|e| panic!("{} / {}: {e}", t.id, o.name));
            assert_eq!(f.offer.asset, o.asset);
            assert_eq!(std::fs::metadata(f.dir.path().join(&o.name)).unwrap().len(), o.size);
            println!("{} {:?}: {} {} bytes sha256:{}", t.id, channel, o.name, o.size, o.sha256);
            let current = Target { version: o.version.clone(), ..t };
            assert!(c.check(&current).unwrap().is_none(), "{} offered its own version again", current.id);
            actual += 1;
        }
        assert_eq!(actual, expected);
    }

    #[test]
    fn path_companions_keep_independent_versions_in_shared_releases() {
        let data = include_bytes!("testdata/path-releases.json").as_slice();
        for (id, name) in [("native.peek", "Peek"), ("native.find", "Find"), ("native.disk", "Disk")] {
            let app = Target { id: id.into(), version: "0.0.0".into(), channel: Channel::Preview };
            let existing = select(&app, data).unwrap().unwrap();
            assert_eq!(existing.name, format!("{name}-Preview-Setup-0.1.0-x64.exe"));
            assert!(existing.fresh && !existing.migration);
            let mut future = release(&app, "0.1.1", b"tools");
            future["tag_name"] = json!("light-v0.3.6");
            assert_eq!(pick(&app, vec![future]).unwrap().unwrap().version, "0.1.1");
            assert!(select(&Target { version: "0.1.0".into(), ..app }, data).unwrap().is_none());
        }
    }

    #[test]
    fn published_path_resolver_matrix() {
        // Trimmed public GitHub response: latest Path, last Path, and original tools.
        let data = include_bytes!("testdata/path-releases.json").as_slice();
        for (version, channel, fresh, migration) in [
            ("0.0.0", Channel::for_fresh_install("native.path"), true, false),
            ("0.3.69", Channel::for_installed_path(true), false, false),
            ("0.3.1", Channel::for_installed_path(false), false, true),
            ("0.3.5", Channel::for_installed_path(false), false, true),
        ] {
            let t = Target { version: version.into(), ..path(channel) };
            let offer = select(&t, data).unwrap().unwrap();
            assert_eq!(offer.name, "Path-Rebuilt-Preview-Setup-0.3.70.exe");
            assert_eq!(offer.version, "0.3.70");
            assert_eq!((offer.fresh, offer.migration), (fresh, migration));
        }
        for version in ["0.3.70", "0.3.71"] {
            let t = Target { version: version.into(), ..path(Channel::for_installed_path(true)) };
            assert!(select(&t, data).unwrap().is_none());
        }
    }

    #[test]
    fn local_path_switch_requires_both_known_installations_and_no_downgrade() {
        for (old, already_full, new, offered) in [
            ("0.3.5", false, "", false),        // old only
            ("0.3.5", false, "0.3.70", true),   // both, with old selected
            ("", false, "0.3.70", false),       // unknown or absent old install
            ("0.3.69", true, "0.3.70", false),   // full already selected
            ("0.3.71", false, "0.3.70", false), // no downgrade
            ("0.3.70", false, "0.3.70", false), // no tie
        ] {
            assert_eq!(path_switch_allowed(old, already_full, new), offered);
        }
    }

    #[test]
    fn path_never_falls_back_to_obsolete_or_unverified_installer() {
        let mut rows: Vec<Value> = serde_json::from_slice(include_bytes!("testdata/path-releases.json")).unwrap();
        let fresh = Target { id: "native.path".into(), version: "0.0.0".into(),
            channel: Channel::for_fresh_install("native.path") };
        let old = rows.last().unwrap().clone();
        assert_eq!(pick(&fresh, vec![old]).unwrap_err(), "На GitHub нет совместимого установщика Path");
        rows[0]["assets"][0]["digest"] = Value::Null;
        assert_eq!(pick(&fresh, rows).unwrap_err(), UNVERIFIED);
    }

    #[test]
    #[ignore = "uses the anonymous GitHub API"]
    fn probe_path_endpoint() {
        let client = Client::new();
        let fresh = Target { id: "native.path".into(), version: "0.0.0".into(),
            channel: Channel::for_fresh_install("native.path") };
        let offer = client.check(&fresh).expect("anonymous public feed").expect("full Path");
        assert!(offer.name.starts_with("Path-Rebuilt-Preview-Setup-"));
        assert!(offer.fresh && !offer.migration);
        let target = Target { version: "0.3.5".into(), channel: Channel::for_installed_path(false), ..fresh };
        let upgrade = client.check(&target).unwrap().expect("manual migration");
        assert_eq!(upgrade.name, offer.name);
        assert!(upgrade.migration && !upgrade.fresh);
        println!("{}: {} bytes, sha256 {}", offer.name, offer.size, offer.sha256);
    }
}
