//! Live feedback for the fixed, reviewed Windows bindings. The table is built into
//! Hub; no installed manifest, URL, launch argument, or Internet response can add an owner.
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
    if v.schema != "native.binding-authorization.v1"
        || v.bridge_rev != "9e259f8dda250699f5ff937f9549b802e9d83e2e"
        || v.sdk_rev != "20a032efec294e3efb025d9d46b6d5470c52b8b6"
        || v.rows.len() > 2
        || !v.rows.iter().all(Proof::valid)
        || v.rows.iter().enumerate().any(|(i, a)| {
            v.rows[..i]
                .iter()
                .any(|b| b.component == a.component || b.asset_id == a.asset_id)
        })
    {
        return None;
    }
    Some(v.rows)
}

fn approved(id: &str) -> Option<&'static Proof> {
    APPROVED.iter().find(|r| r.component == id)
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
) -> std::io::Result<&'static str> {
    use native_bridge::integration_binding::synchronize;
    use std::io::ErrorKind;
    let (Some(owner), Some(proof)) = (owner(id), approved(id)) else {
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
    match super::versions::checked_binding_owner(&app, proof) {
        Ok(None) => Ok(if enabled {
            "Связь включена. Системная клавиша управляется в приложении."
        } else {
            "Связь отключена. Системная клавиша управляется в приложении."
        }),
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

#[cfg(test)]
mod tests {
    use super::*;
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
    fn only_the_two_reviewed_first_party_records_can_enable_the_protocol() {
        assert_eq!(approved("native.clip").unwrap().version(), "0.9.8");
        assert_eq!(approved("native.srez").unwrap().version(), "0.1.25");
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
}
