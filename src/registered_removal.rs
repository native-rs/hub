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
fn known_nsis(key: &str, version: &str) -> bool {
    matches!(
        (key, version),
        (
            "native.Peek.Preview" | "native.Find.Preview" | "native.Disk.Preview",
            "0.1.0"
        ) | ("native.Flow.Preview", "0.3.0")
            | ("native.Run.Preview", "0.2.0")
            | ("native.Path.Preview.Local", "0.3.5")
    )
}

/// Lightweight availability is recalculated by the worker, never by the render thread.
/// No alternate candidate is selected by directory listing or presence of a nearby executable.
pub(crate) fn uninstaller(app: &Installation) -> Option<(PathBuf, &'static [&'static str])> {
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
    for name in ["Uninstall.exe", "unins000.exe"] {
        let path = folder.join(name);
        let Some(family) = family(&path, &ordinary, quiet.as_deref(), known_nsis(id, &version))
        else {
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
            Family::Nsis if app.id != "native.shell" => NSIS,
            _ => return None,
        };
        return Some((path, args));
    }
    None
}

/// Hold the selected local remover against replacement while revalidating and starting it.
pub(crate) fn start_removal(
    app: &Installation,
    program: &Path,
    args: &[&str],
) -> Option<io::Result<(Child, crate::removal::Removal)>> {
    let _hold = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(program)
        .ok()?;
    let (again, fixed) = uninstaller(app)?;
    if again != program || fixed != args {
        return None;
    }
    let receipt = if fixed == SDK {
        Some(again.clone())
    } else {
        None
    };
    let state = crate::removal::Removal::new(app.executable.clone(), receipt);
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
