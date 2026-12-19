//! Resolve a user-selected uninstall to a known registered program only. Never execute a registry
//! command string. All child arguments are supplied by Hub, never by Windows Installed Apps.
use super::{
    PATH_FULL_ARP, installed_version, keys, read_optional, sdk_cleanup_receipt, shell_session,
    uninstall_key,
};
use native_contracts::runtime::Installation;
use std::{
    fs, io,
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    process::{Child, Command},
};

const SDK: &[&str] = &["/silent"];
const NSIS: &[&str] = &["/S"];
const INNO: &[&str] = &["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"];

fn cmd_is(text: &str, program: &Path, suffix: &str) -> bool {
    program.to_str().is_some_and(|s| {
        !s.contains(['"', '\0'])
            && (text.eq_ignore_ascii_case(&format!("\"{s}\"{suffix}"))
                || (!s.chars().any(char::is_whitespace)
                    && text.eq_ignore_ascii_case(&format!("{s}{suffix}"))))
    })
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Family {
    Sdk,
    Nsis,
    Inno,
}

fn family(program: &Path, ordinary: &str, quiet: Option<&str>, legacy: bool) -> Option<Family> {
    if !cmd_is(ordinary, program, "") {
        return None;
    }
    let name = program.file_name()?.to_str()?;
    if name.eq_ignore_ascii_case("unins000.exe") {
        return quiet
            .is_none_or(|q| {
                cmd_is(q, program, " /SILENT")
                    || cmd_is(q, program, " /VERYSILENT")
                    || cmd_is(q, program, " /VERYSILENT /SUPPRESSMSGBOXES /NORESTART")
            })
            .then_some(Family::Inno);
    }
    if !name.eq_ignore_ascii_case("Uninstall.exe") {
        return None;
    }
    match quiet {
        Some(q) if cmd_is(q, program, " /silent") => Some(Family::Sdk),
        None if legacy => Some(Family::Nsis),
        _ => None,
    }
}

// These releases are known to have shipped NSIS, no quiet entry and /S. Never infer a legacy
// invocation from the absence of QuietUninstallString on a newer or unrecognised registered build.
fn known_nsis(key: &str, version: &str) -> Option<&'static str> {
    Some(match (key, version) {
        ("native.Peek.Preview", "0.1.0") => {
            "6067e3d621f1b3f33cf9b29fbee0836f27a3b3b3b1f640edefa5ce69d8cda9ae"
        }
        ("native.Find.Preview", "0.1.0") => {
            "d323818783313966245dc49b1b158a1ea945acd3cffbf0fde186c1a693c9c395"
        }
        ("native.Disk.Preview", "0.1.0") => {
            "fadc6a2ebcfe644f4f5422b9a0daa22b204fad36486e465379ac3c01e98f3b56"
        }
        ("native.Run.Preview", "0.2.0") => {
            "e74b27885305d6e4c1372e855ed50b787b91e32409e31bb05a5337ef00d11802"
        }
        ("native.Clip.Preview", "0.9.0") => {
            "8fd09dbfe1fed3728937a659c24da406638582b98be0ddea30c5be513ca0fd84"
        }
        ("native.Srez.Preview", "0.1.16") => {
            "9b8c03d310e613e939a7d7edc3ee2cfed291a0708f859ee9558b1a2e788272a2"
        }
        ("native.Flow.Preview", "0.3.0") => {
            "1d3190c7247e9b9452092583e1c1e8e6a98e38256b2688cd70df0a4a3135f5c4"
        }
        ("native.Path.Preview.Local", "0.3.5") => {
            "37456ef30358cee474ef4ce55115ebbf92853852f3d5276ce494a740a160a8fa"
        }
        _ => return None,
    })
}

struct Registered {
    path: PathBuf,
    args: &'static [&'static str],
    uninstall_key: Vec<u16>,
    legacy_hash: Option<&'static str>,
}

fn matches_legacy(mut bytes: impl io::Read, expected: &str) -> bool {
    use sha2::{Digest, Sha256};
    let mut sha = Sha256::new();
    if io::copy(&mut io::Read::take(&mut bytes, 1024 * 1024 + 1), &mut sha)
        .is_ok_and(|n| n > 0 && n <= 1024 * 1024)
    {
        format!("{:x}", sha.finalize()) == expected
    } else {
        false
    }
}

/// Lightweight availability is recalculated by the worker, never by the render thread.
/// No alternate candidate is selected by directory listing or presence of a nearby executable.
fn registered(app: &Installation) -> Option<Registered> {
    if app.id == "native.hub" || !shell_session::plain(&app.executable) {
        return None;
    }
    if app.id == "native.shell" {
        shell_session::verified(app)?;
    }
    let mut matches = keys(&app.id)
        .iter()
        .filter_map(|&id| installed_version(&app.executable, id).map(|version| (id, version)));
    let (id, version) = matches.next()?;
    if matches.next().is_some() {
        return None;
    }
    let key = uninstall_key(id);
    let ordinary = read_optional(&key, "UninstallString").ok()??;
    let quiet = read_optional(&key, "QuietUninstallString").ok()?;
    let parent = app.executable.parent()?;
    let folder = if id == PATH_FULL_ARP {
        parent.parent()?
    } else {
        parent
    };
    // Extension manifests construct their local paths using Rust Path::join, which can retain
    // mixed separators. Windows registration writes native separators. Use one spelling of
    // this already validated local folder before composing the two permitted filenames.
    let folder = PathBuf::from(folder.to_str()?.replace('/', "\\"));
    let legacy_hash = known_nsis(id, &version);
    for name in ["Uninstall.exe", "unins000.exe"] {
        let path = folder.join(name);
        let Some(family) = family(&path, &ordinary, quiet.as_deref(), legacy_hash.is_some()) else {
            continue;
        };
        if !shell_session::plain(&path) {
            return None;
        }
        let args = match family {
            Family::Sdk => {
                sdk_cleanup_receipt(app, &path, SDK)?;
                SDK
            }
            Family::Inno
                if app.id != "native.shell"
                    && shell_session::plain(&folder.join("unins000.dat")) =>
            {
                INNO
            }
            Family::Nsis if app.id != "native.shell" => {
                let publisher = read_optional(&key, "Publisher").ok()??;
                let icon = read_optional(&key, "DisplayIcon").ok()??;
                if publisher != "native."
                    || !app
                        .executable
                        .to_str()
                        .is_some_and(|p| p.replace('/', "\\").eq_ignore_ascii_case(&icon))
                {
                    return None;
                }
                NSIS
            }
            _ => return None,
        };
        return Some(Registered {
            path,
            args,
            uninstall_key: key,
            legacy_hash: if family == Family::Nsis {
                legacy_hash
            } else {
                None
            },
        });
    }
    None
}

pub(crate) fn uninstaller(app: &Installation) -> Option<(PathBuf, &'static [&'static str])> {
    let entry = registered(app)?;
    Some((entry.path, entry.args))
}

/// Return the exact registered SDK program for the same ARP key.
pub(super) fn verified_sdk(app: &Installation, key: &[u16]) -> Option<PathBuf> {
    let entry = registered(app)?;
    (entry.args == SDK && entry.uninstall_key == key).then_some(entry.path)
}

/// Hold the selected local remover against replacement while revalidating and starting it.
pub(crate) fn start_removal(
    app: &Installation,
    program: &Path,
    args: &[&str],
) -> Option<io::Result<(Child, crate::removal::Removal)>> {
    let hold = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(program)
        .ok()?;
    let Registered {
        path: again,
        args: fixed,
        uninstall_key,
        legacy_hash,
    } = registered(app)?;
    if legacy_hash.is_some_and(|expected| !matches_legacy(&hold, expected)) {
        return None;
    }
    if again != program || fixed != args {
        return None;
    }
    let receipt = if fixed == SDK {
        Some(again.clone())
    } else {
        None
    };
    let state = crate::removal::Removal::new(app.executable.clone(), receipt)
        .with_windows_registration(uninstall_key);
    Some(
        Command::new(again)
            .args(fixed)
            .spawn()
            .map(|child| (child, state)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_identity_and_bytes_are_both_required() {
        let expected = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert!(matches_legacy(&b"abc"[..], expected));
        assert!(!matches_legacy(&b"abd"[..], expected));
        assert!(!matches_legacy(&b""[..], expected));
        assert!(known_nsis("native.Run.Preview", "0.2.0").is_some());
        assert_eq!(known_nsis("native.Run.Preview", "0.2.1"), None);
        assert!(known_nsis("native.Srez.Preview", "0.1.16").is_some());
        assert_eq!(known_nsis("native.Srez.Preview", "0.1.22"), None);
    }

    #[test]
    fn only_a_registered_same_program_and_known_quiet_form_match() {
        let folder = Path::new(r"C:\Programs\native тест");
        let ns = folder.join("Uninstall.exe");
        let ino = folder.join("unins000.exe");
        let n = format!("\"{}\"", ns.display());
        let i = format!("\"{}\"", ino.display());
        assert_eq!(
            family(&ns, &n, Some(&(n.clone() + " /silent")), false),
            Some(Family::Sdk)
        );
        assert_eq!(family(&ns, &n, None, true), Some(Family::Nsis));
        assert_eq!(
            family(&ino, &i, Some(&(i.clone() + " /SILENT")), false),
            Some(Family::Inno)
        );
        assert_eq!(family(&ino, &i, None, false), Some(Family::Inno));
        let plain = Path::new(r"C:\Apps\Flow\unins000.exe");
        assert!(cmd_is(
            r"C:\Apps\Flow\unins000.exe /SILENT",
            plain,
            " /SILENT"
        ));
        assert!(!cmd_is(
            &format!("{} /SILENT", ino.display()),
            &ino,
            " /SILENT"
        ));
        assert_eq!(family(&ns, &i, None, true), None);
        assert_eq!(family(&ino, &n, None, false), None);
        assert_eq!(family(&ns, &n, None, false), None);
        assert_eq!(family(&ns, &n, Some(&(i.clone() + " /silent")), true), None);
        assert_eq!(
            family(&ino, &(i.clone() + " /different"), None, false),
            None
        );
        assert_eq!(family(&ino, &i, Some(""), false), None);
    }
}
