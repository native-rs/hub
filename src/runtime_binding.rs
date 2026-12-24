//! Live feedback for the fixed, reviewed Windows bindings. The table is built into
//! Hub; no installed manifest, URL, launch argument, or unsigned Internet response can add an owner.
//! A future keyless release proof can use the same installed guards only after
//! the separately reviewed immutable signing authority is provisioned.
use native_bridge::integration_binding::{Binding, Outcome, Owner};
use serde::Deserialize;
use std::sync::LazyLock;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Authorization {
    schema: String,
    bridge_rev: String,
    sdk_rev: String,
    rows: Vec<Proof>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Proof {
    component: String,
    protocol: String,
    repo: String,
    repo_id: u64,
    release_id: u64,
    tag: String,
    commit: String,
    prerelease: bool,
    family: String,
    pub(crate) arp: String,
    pub(crate) publisher: String,
    asset: String,
    asset_id: u64,
    asset_bytes: u64,
    asset_sha256: String,
    pub(crate) exe: String,
    pub(crate) exe_bytes: u64,
    pub(crate) exe_sha256: String,
    attestation_run: u64,
    attestation_job: u64,
    attestation_artifact: u64,
    attestation_sha256: String,
}

const TABLE: &str = include_str!("../assets/runtime-binding.v1.json");
static APPROVED: LazyLock<Vec<Proof>> = LazyLock::new(|| parse(TABLE).unwrap_or_default());

pub(crate) fn owner(id: &str) -> Option<Owner> {
    match id {
        "native.clip" => Some(Owner::Clip),
        "native.srez" => Some(Owner::Srez),
        _ => None,
    }
}

fn identity(owner: Owner) -> (&'static str, u64, &'static str, &'static str, &'static str) {
    match owner {
        Owner::Clip => (
            "native-rs/clip",
            1491166842,
            "windows.clipboard.sync.v1",
            "native.Clip.Preview_is1",
            "Buffer.exe",
        ),
        Owner::Srez => (
            "native-rs/srez",
            1491166455,
            "windows.snipping.sync.v1",
            "native.Srez.Preview_is1",
            "Srez.exe",
        ),
    }
}

fn hex_len(input: &str, len: usize) -> bool {
    input.len() == len
        && input
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

impl Proof {
    pub(crate) fn version(&self) -> &str {
        self.tag.strip_prefix('v').unwrap_or_default()
    }

    fn valid(&self) -> bool {
        let Some(owner) = owner(&self.component) else {
            return false;
        };
        let (repo, repo_id, protocol, arp, exe) = identity(owner);
        let name = match owner {
            Owner::Clip => "Clip",
            Owner::Srez => "Srez",
        };
        self.repo == repo
            && self.repo_id == repo_id
            && self.protocol == protocol
            && self.publisher == "native."
            && self.family == "native-setup"
            && self.arp == arp
            && self.exe == exe
            && !self.prerelease
            && crate::packages::number(self.version()).is_some()
            && self.asset == format!("{name}-Preview-Setup-{}-x64.exe", self.version())
            && hex_len(&self.commit, 40)
            && hex_len(&self.asset_sha256, 64)
            && hex_len(&self.exe_sha256, 64)
            && hex_len(&self.attestation_sha256, 64)
            && self.release_id > 0
            && self.asset_id > 0
            && self.attestation_artifact > 0
            && self.attestation_run > 0
            && self.attestation_job > 0
            && (1..=96 * 1024 * 1024).contains(&self.exe_bytes)
            && (1..=96 * 1024 * 1024).contains(&self.asset_bytes)
    }
}

fn parse(s: &str) -> Option<Vec<Proof>> {
    let v: Authorization = serde_json::from_str(s).ok()?;
    // A third owner proof is allowed only for this reviewed Srez transition.
    // Unknown/future tags and every other owner keep the normal two-proof limit.
    let srez_trio = v.rows.iter().filter(|p| p.component == "native.srez").all(|p|
        matches!(p.tag.as_str(), "v0.1.25" | "v0.1.26" | "v0.1.27"));
    if v.schema != "native.binding-authorization.v1"
        || v.bridge_rev != "80cc2c43728a94cc52830760ac437de21b75ff17"
        || v.sdk_rev != "67d01a2783b73f288c7a04e0262c3ce936ded147"
        || v.rows.len() > 5
        || !v.rows.iter().all(Proof::valid)
        || v.rows.iter().enumerate().any(|(i, a)| {
            let previous = &v.rows[..i];
            let limit = if a.component == "native.srez" && srez_trio { 3 } else { 2 };
            previous.iter().filter(|b| b.component == a.component).count() >= limit
                || previous.iter().any(|b| {
                    b.asset_id == a.asset_id
                        || b.release_id == a.release_id
                        || (b.component == a.component
                            && (b.tag == a.tag
                                || b.exe_sha256 == a.exe_sha256
                                || b.asset_sha256 == a.asset_sha256))
                })
        })
    {
        return None;
    }
    Some(v.rows)
}

// A non-match is exclusively an installed version outside this exact proof.
// Never try another row after a failed ownership/receipt/file check. A returned
// file guard lives until the original bounded request and its final checks end.
#[cfg(any(windows, test))]
fn checked_for<T, E>(
    records: &[Proof],
    id: &str,
    check: impl FnMut(&Proof) -> Result<Option<T>, E>,
) -> Result<Option<T>, E> {
    records
        .iter()
        .filter(|p| p.component == id)
        .map(check)
        .find_map(Result::transpose)
        .transpose()
}

#[cfg(any(windows, test))]
fn statically_known(id: &str, version: &str) -> bool {
    APPROVED.iter().any(|proof| proof.component == id && proof.version() == version)
}

#[cfg(any(windows, test))]
pub(crate) fn blocks_live_during_install(id: &str, installing: Option<&str>) -> bool {
    installing == Some(id)
}

fn message(enabled: bool, result: Outcome) -> &'static str {
    match (enabled, result) {
        (false, Outcome::Applied(Binding::NotOwned)) => {
            "Связь отключена. Системная клавиша отпущена."
        }
        (true, Outcome::Applied(Binding::Owned)) => "Связь включена. Системная клавиша активна.",
        (true, Outcome::Applied(Binding::NotOwned)) => {
            "Связь включена. Системная клавиша не назначена."
        }
        (false, Outcome::Deferred) => "Связь отключена. Клавиша будет проверена при запуске.",
        (true, Outcome::Deferred) => "Связь включена. Клавиша будет проверена при запуске.",
        (false, _) => "Связь отключена. Состояние системной клавиши не подтверждено.",
        (true, _) => "Связь включена. Состояние системной клавиши не подтверждено.",
    }
}

#[cfg(windows)]
pub(crate) fn set(
    catalog: &native_contracts::runtime::Catalog,
    id: &str,
    enabled: bool,
    pending: &mut super::signed_binding::Pending,
) -> std::io::Result<&'static str> {
    use native_bridge::integration_binding::synchronize;
    use std::io::ErrorKind;
    // A later click supersedes any still-checking request for this owner.
    pending.supersede_choice(id);
    let Some(owner) = owner(id).filter(|_| APPROVED.iter().any(|r| r.component == id)) else {
        return super::perform(
            catalog,
            super::Command::Link {
                id: id.into(),
                enabled,
            },
        );
    };
    let before = catalog.find(id).ok_or(ErrorKind::NotFound)?;
    catalog.set_enabled(id, enabled)?;
    let confirm_desired = || -> std::io::Result<()> {
        (catalog.read_integration_enabled(id)? == enabled)
            .then_some(())
            .ok_or_else(|| ErrorKind::WouldBlock.into())
    };
    confirm_desired()?;
    let same_installation = || {
        catalog
            .find(id)
            .filter(|a| a.executable == before.executable)
    };
    let Some(app) = same_installation() else {
        return Ok(message(enabled, Outcome::Unconfirmed));
    };
    match checked_for(&APPROVED, id, |proof| {
        super::versions::checked_binding_owner(&app, proof)
    }) {
        Ok(None) => {
            // No static exact version matched: verify only the same registered
            // native-family release. Never fall back after a static mismatch.
            if native_binding_release::provisioned()
                && let Some(version) = super::versions::binding_candidate_version(&app)
            {
                if statically_known(id, &version) {
                    // Registry version raced the static scan. A statically
                    // pinned version can never retry through the dynamic path.
                    return Ok(message(enabled, Outcome::Unconfirmed));
                }
                return Ok(match pending.start(super::signed_binding::Request {
                    id: id.into(),
                    executable: app.executable.clone(),
                    version,
                    enabled,
                }) {
                    Ok(true) => if enabled {
                        "Связь включена. Проверяем подпись выпуска…"
                    } else {
                        "Связь отключена. Проверяем подпись выпуска…"
                    },
                    Ok(false) => link_only(enabled),
                    Err(_) => message(enabled, Outcome::Unconfirmed),
                });
            }
            Ok(link_only(enabled))
        },
        Err(_) => Ok(message(enabled, Outcome::Unconfirmed)),
        Ok(Some(_hold)) => {
            confirm_desired()?;
            if same_installation().is_none() {
                return Ok(message(enabled, Outcome::Unconfirmed));
            }
            let outcome = synchronize(owner, &app.executable, enabled);
            confirm_desired()?;
            Ok(message(
                enabled,
                if same_installation().is_some() {
                    outcome
                } else {
                    Outcome::Unconfirmed
                },
            ))
        }
    }
}

#[cfg(windows)]
fn link_only(enabled: bool) -> &'static str {
    if enabled {
        "Связь включена. Системная клавиша управляется в приложении."
    } else {
        "Связь отключена. Системная клавиша управляется в приложении."
    }
}

// This conversion is private and can only be reached with the opaque verified
// release from native-binding-release. A deserialized Proof is never accepted
// as dynamic authority; the original strict installed-state check still runs.
#[cfg(windows)]
fn dynamic_proof(verified: &native_binding_release::VerifiedRelease) -> Proof {
    let p = verified.proof();
    Proof {
        component: p.component.clone(),
        protocol: p.protocol.clone(),
        repo: p.repo.clone(),
        repo_id: p.repo_id,
        release_id: p.release_id,
        tag: p.tag.clone(),
        commit: p.commit.clone(),
        prerelease: p.prerelease,
        family: p.family.clone(),
        arp: p.arp.clone(),
        publisher: p.publisher.clone(),
        asset: p.asset.clone(),
        asset_id: p.asset_id,
        asset_bytes: p.asset_bytes,
        asset_sha256: p.asset_sha256.clone(),
        exe: p.exe.clone(),
        exe_bytes: p.exe_bytes,
        exe_sha256: p.exe_sha256.clone(),
        attestation_run: p.attestation_run,
        attestation_job: p.attestation_job,
        attestation_artifact: p.attestation_artifact,
        attestation_sha256: p.attestation_sha256.clone(),
    }
}

/// Finish only a user-initiated link action whose exact installation and
/// requested state have not changed. The network thread never sends IPC.
#[cfg(windows)]
pub(crate) fn finish_pending(
    catalog: &native_contracts::runtime::Catalog,
    request: &super::signed_binding::Request,
    result: std::io::Result<Option<native_binding_release::VerifiedRelease>>,
) -> Option<&'static str> {
    use native_bridge::integration_binding::synchronize;
    let owner = owner(&request.id)?;
    let enabled = request.enabled;
    if statically_known(&request.id, &request.version) {
        return Some(message(enabled, Outcome::Unconfirmed));
    }
    let confirm_desired = || {
        catalog.read_integration_enabled(&request.id).ok() == Some(enabled)
    };
    let same_installation = || {
        catalog.find(&request.id).filter(|a| {
            a.executable == request.executable
                && super::versions::binding_candidate_version(a).as_deref() == Some(request.version.as_str())
        })
    };
    if !confirm_desired() {
        // A subsequent explicit choice supersedes this one entirely.
        return None;
    }
    let Some(app) = same_installation() else {
        return Some(message(enabled, Outcome::Unconfirmed));
    };
    let verified = match result {
        Ok(Some(verified)) => verified,
        Ok(None) => return Some(link_only(enabled)),
        Err(_) => return Some(message(enabled, Outcome::Unconfirmed)),
    };
    let proof = dynamic_proof(&verified);
    if proof.component != request.id || proof.version() != request.version || !proof.valid() {
        return Some(message(enabled, Outcome::Unconfirmed));
    }
    // Reuse the exact ARP/publisher/path/receipt/PE guards, held through IPC
    // and through the final current-installation and desired-state checks.
    let Ok(Some(_hold)) = super::versions::checked_binding_owner(&app, &proof) else {
        return Some(message(enabled, Outcome::Unconfirmed));
    };
    if !confirm_desired() || same_installation().is_none() {
        return Some(message(enabled, Outcome::Unconfirmed));
    }
    let outcome = synchronize(owner, &app.executable, enabled);
    if !confirm_desired() {
        return Some(message(enabled, Outcome::Unconfirmed));
    }
    Some(message(
        enabled,
        if same_installation().is_some() { outcome } else { Outcome::Unconfirmed },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_static_version_never_routes_to_dynamic_approval() {
        for v in ["0.9.8","0.9.9"] { assert!(statically_known("native.clip",v)); }
        for v in ["0.1.25","0.1.26","0.1.27"] { assert!(statically_known("native.srez",v)); }
        assert!(!statically_known("native.clip","0.9.10"));
        assert!(!statically_known("native.clip","0.9.12"));
        assert!(!statically_known("native.srez","0.1.28"));
        assert!(!statically_known("native.srez","0.1.30"));
        assert!(!statically_known("native.clip","0.1.27"));
    }

    #[test]
    fn live_ipc_is_deferred_during_same_component_install_only() {
        assert!(blocks_live_during_install("native.clip",Some("native.clip")));
        assert!(!blocks_live_during_install("native.clip",Some("native.flow")));
        assert!(!blocks_live_during_install("native.clip",None));
    }

    #[test]
    fn only_a_current_owner_ack_makes_a_claim_about_the_key() {
        let off = |o| message(false, o);
        assert!(off(Outcome::Applied(Binding::NotOwned)).contains("отпущена"));
        for other in [
            Outcome::Applied(Binding::Owned),
            Outcome::Conflict,
            Outcome::Unconfirmed,
            Outcome::Deferred,
            Outcome::Unsupported,
        ] {
            assert!(!off(other).contains("отпущена"));
        }
        assert!(!message(true, Outcome::Applied(Binding::NotOwned)).contains("активна"));
        assert!(owner("native.shell").is_none());
    }
    #[test]
    fn only_the_reviewed_first_party_records_can_enable_the_protocol() {
        let live: Vec<_> = APPROVED.iter().map(|p| (p.component.as_str(), p.version())).collect();
        assert_eq!(live, [("native.clip", "0.9.8"), ("native.srez", "0.1.25"), ("native.srez", "0.1.26"), ("native.clip", "0.9.9"), ("native.srez", "0.1.27")]);
        for (old, new) in [
            ("native-rs/clip", "native-other/clip"),
            ("1491166455", "1491166456"),
            ("windows.clipboard.sync.v1", "run-anything"),
            ("native.Srez.Preview_is1", "native.Srez"),
            ("false", "true"),
            ("Clip-Preview-Setup", "Clip-Setup"),
        ] {
            assert!(parse(&TABLE.replace(old, new)).is_none());
        }
    }

    // Synthetic identity only inside tests; no new signer or release is approved.
    fn synthetic(ordinal: u64) -> serde_json::Value {
        let v: serde_json::Value = serde_json::from_str(TABLE).unwrap();
        let mut row = v["rows"][1].clone();
        row["tag"] = format!("v99.0.{ordinal}").into();
        row["asset"] = format!("Srez-Preview-Setup-99.0.{ordinal}-x64.exe").into();
        row["release_id"] = (100 + ordinal).into();
        row["asset_id"] = (200 + ordinal).into();
        row["asset_sha256"] = format!("{:064x}", 300 + ordinal).into();
        row["exe_sha256"] = format!("{:064x}", 400 + ordinal).into();
        row
    }

    fn with(rows: impl IntoIterator<Item = serde_json::Value>) -> Option<Vec<Proof>> {
        let mut src: serde_json::Value = serde_json::from_str(TABLE).unwrap();
        let base = src["rows"].as_array_mut().unwrap();
        base.retain(|p| p["component"] != "native.srez" || p["tag"] == "v0.1.25");
        base.extend(rows);
        parse(&src.to_string())
    }

    #[test]
    fn exact_rollover_keeps_old_and_new_but_unknown_is_link_only() {
        let mut rows = with([synthetic(1)]).unwrap();
        for _ in 0..2 {
            for (id, version, expected) in [
                ("native.srez", "0.1.25", true),
                ("native.srez", "99.0.1", true),
                ("native.srez", "99.0.2", false),
                ("native.clip", "0.9.8", true),
                ("native.clip", "0.9.9", true),
                ("native.clip", "99.0.1", false),
                ("native.shell", "99.0.1", false),
            ] {
                let found: Result<_, ()> = checked_for(&rows, id, |p| {
                    assert_eq!(p.component.as_str(), id);
                    Ok((p.version() == version).then_some(()))
                });
                assert_eq!(found, Ok(expected.then_some(())));
            }
            rows.reverse();
        }
    }

    #[test]
    fn only_the_exact_srez_trio_can_coexist_in_any_order() {
        let v: serde_json::Value = serde_json::from_str(TABLE).unwrap();
        let proofs = v["rows"].as_array().unwrap();
        let row = |tag: &str| proofs.iter().find(|p| p["tag"] == tag).unwrap().clone();
        assert!(with([row("v0.1.26"), row("v0.1.27")]).is_some());
        assert!(with([row("v0.1.27"), row("v0.1.26")]).is_some());
        assert!(with([row("v0.1.26"), synthetic(1)]).is_none());
        assert!(with([synthetic(1), row("v0.1.27")]).is_none());

        // With only two Srez rows, a third Clip row is still disallowed.
        let mut table = v.clone();
        let rows = table["rows"].as_array_mut().unwrap();
        rows.retain(|p| p["tag"] != "v0.1.27");
        let mut third_clip = row("v0.9.9");
        third_clip["tag"] = "v99.1.0".into();
        third_clip["asset"] = "Clip-Preview-Setup-99.1.0-x64.exe".into();
        third_clip["release_id"] = 333.into();
        third_clip["asset_id"] = 444.into();
        third_clip["asset_sha256"] = format!("{:064x}", 555).into();
        third_clip["exe_sha256"] = format!("{:064x}", 666).into();
        rows.push(third_clip);
        assert!(parse(&table.to_string()).is_none());
    }

    #[test]
    fn no_fallback_after_identity_error_and_no_ambiguous_proofs() {
        let rows = with([synthetic(1)]).unwrap();
        let mut attempts = 0;
        let result: Result<Option<()>, _> = checked_for(&rows, "native.srez", |_| {
            attempts += 1;
            Err("invalid registration, receipt or content")
        });
        assert_eq!(attempts, 1);
        assert!(result.is_err());

        let original: serde_json::Value = serde_json::from_str(TABLE).unwrap();
        for field in ["tag", "asset_id", "release_id", "asset_sha256", "exe_sha256"] {
            let mut third = synthetic(1);
            third[field] = original["rows"][1][field].clone();
            if field == "tag" {
                third["asset"] = original["rows"][1]["asset"].clone();
            }
            assert!(with([third]).is_none(), "{field}");
        }
        let mut cross_owner = synthetic(1);
        cross_owner["asset_id"] = original["rows"][0]["asset_id"].clone();
        assert!(with([cross_owner]).is_none());
        assert!(with([synthetic(1), synthetic(2)]).is_none());
    }
}
