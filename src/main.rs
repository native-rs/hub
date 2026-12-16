#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
use native_contracts::{
    Action, CaptureMode,
    runtime::{Catalog, activate, request},
};
use serde::Deserialize;
use std::io;

#[cfg(any(windows, test))]
mod catalog;
#[cfg(windows)]
mod control;
#[cfg(windows)]
mod hub_view;
#[cfg(all(windows, feature = "owned-lifecycle-review"))]
mod lifecycle_review;
#[cfg(windows)]
mod online;
#[cfg(any(windows, test))]
mod packages;
#[cfg(any(windows, test))]
mod releases;
#[cfg(any(windows, test))]
mod shell_package;
#[cfg(windows)]
mod tray;

fn pilot_review(id: &str) -> bool {
    cfg!(feature = "owned-lifecycle-review") && matches!(id, "native.shell" | "native.pack")
}

const ID: &str = "native.hub";
#[derive(Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case", deny_unknown_fields)]
enum Command {
    Refresh,
    #[cfg(windows)]
    Core {
        change: control::Change,
    },
    #[cfg(windows)]
    Preferences {
        list: bool,
        alphabetical: bool,
    },
    #[cfg(windows)]
    CheckUpdates,
    #[cfg(windows)]
    AutoCheck {
        enabled: bool,
    },
    #[cfg(windows)]
    Tray {
        enabled: bool,
    },
    #[cfg(windows)]
    Theme {
        theme: native_contracts::core::Theme,
    },
    #[cfg(windows)]
    Download {
        id: String,
        version: String,
    },
    #[cfg(windows)]
    UpdateAll,
    #[cfg(windows)]
    CancelDownload,
    #[cfg(windows)]
    Apply {
        id: String,
        version: String,
    },
    #[cfg(windows)]
    SwitchPath {
        old_version: String,
        version: String,
    },
    #[cfg(windows)]
    Remove {
        id: String,
    },
    #[cfg(windows)]
    ShellSession { enabled: bool },
    #[cfg(all(windows, feature = "owned-lifecycle-review"))]
    InspectLifecycle { id: String },
    InstalledApps,
    Open {
        id: String,
    },
    Folder {
        id: String,
    },
    Link {
        id: String,
        enabled: bool,
    },
    Capture,
    Pause {
        paused: bool,
    },
    Settings,
}

fn perform(c: &Catalog, cmd: Command) -> io::Result<&'static str> {
    let req = match cmd {
        #[cfg(windows)]
        Command::ShellSession { enabled } => {
            if pilot_review("native.shell") { return Err(io::ErrorKind::PermissionDenied.into()); }
            return Ok(if enabled {
                versions::enable_shell(c)
            } else {
                versions::disable_shell(c).map(|_| "Shell отключён")
            }.unwrap_or_else(|message| message));
        }
        // Never allow generic launch, shortcut or link commands to bypass the session contract.
        Command::Open { ref id } | Command::Link { ref id, .. } if id == "native.shell" => {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        Command::InstalledApps => {
            #[cfg(windows)]
            {
                use windows_sys::{Win32::UI::Shell::ShellExecuteW, w};
                let result = unsafe {
                    ShellExecuteW(
                        std::ptr::null_mut(),
                        w!("open"),
                        w!("ms-settings:appsfeatures"),
                        std::ptr::null(),
                        std::ptr::null(),
                        1,
                    )
                };
                if result as isize <= 32 {
                    return Err(io::Error::other("Windows Settings"));
                }
            }
            return Ok("Открыты параметры Windows");
        }
        #[cfg(windows)]
        Command::Core { .. }
        | Command::CheckUpdates
        | Command::AutoCheck { .. }
        | Command::Tray { .. }
        | Command::Theme { .. }
        | Command::Download { .. }
        | Command::CancelDownload
        | Command::UpdateAll
        | Command::Apply { .. }
        | Command::Remove { .. }
        | Command::SwitchPath { .. }
        | Command::Preferences { .. } => {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        Command::Refresh => return Ok(""),
        Command::Link { id, enabled } => {
            if pilot_review(&id) { return Err(io::ErrorKind::PermissionDenied.into()); }
            if id == ID || c.find(&id).is_none() {
                return Err(io::ErrorKind::NotFound.into());
            }
            c.set_enabled(&id, enabled)?;
            return Ok(if enabled {
                "Связь включена"
            } else {
                "Связь отключена. Файлы и настройки сохранены."
            });
        }
        #[cfg(all(windows, feature = "owned-lifecycle-review"))]
        Command::InspectLifecycle { .. } => return Err(io::ErrorKind::InvalidInput.into()),
        Command::Folder { ref id } | Command::Open { ref id }
            if pilot_review(id) => {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        Command::Folder { id } => {
            let app = c.find(&id).ok_or(io::ErrorKind::NotFound)?;
            let dir = app.executable.parent().ok_or(io::ErrorKind::NotFound)?;
            #[cfg(windows)]
            {
                let root = std::env::var_os("SystemRoot").ok_or(io::ErrorKind::NotFound)?;
                let _process =
                    std::process::Command::new(std::path::PathBuf::from(root).join("explorer.exe"))
                        .arg(dir)
                        .spawn()?;
            }
            #[cfg(not(windows))]
            let _ = dir;
            return Ok("Папка открыта");
        }
        Command::Open { id } if id != ID => activate(ID, &id)?,
        Command::Open { .. } => return Err(io::ErrorKind::InvalidInput.into()),
        Command::Capture => request(
            ID,
            Action::CaptureOpen {
                mode: CaptureMode::Region,
            },
        )?,
        Command::Settings => request(ID, Action::CaptureSettings {})?,
        Command::Pause { paused } => request(ID, Action::ClipPause { paused })?,
    };
    if !c.enabled(ID) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let result = native_bridge::host::handle(c, &req);
    match result.status {
        native_contracts::Status::Accepted => Ok("Команда передана"),
        native_contracts::Status::Denied => Err(io::ErrorKind::PermissionDenied.into()),
        _ => Err(io::ErrorKind::NotFound.into()),
    }
}
#[cfg(windows)]
mod versions;
#[cfg(windows)]
mod window;
fn main() {
    #[cfg(windows)]
    if std::env::args_os()
        .nth(1)
        .is_some_and(|s| s == "--native-remove-startup")
    {
        control::remove_own_startup();
        tray::end_hidden_hub();
        return;
    }
    if std::env::args_os()
        .nth(1)
        .is_some_and(|s| s == "--native-register")
    {
        std::process::exit(i32::from(
            native_contracts::runtime::register_self(ID).is_err(),
        ));
    }
    #[cfg(windows)]
    if let Err(e) = window::run() {
        eprintln!("{e}");
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::MessageBoxW(
                std::ptr::null_mut(),
                windows_sys::w!(
                    "Не удалось создать окно. Проверьте драйвер графики и повторите запуск."
                ),
                windows_sys::w!("native."),
                16,
            );
        };
        std::process::exit(1);
    }
    #[cfg(not(windows))]
    {
        let _ = perform;
        eprintln!("Windows 11 required")
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shell_never_uses_generic_open_or_link() {
        let tmp = tempfile::tempdir().unwrap();
        let c = Catalog::new(tmp.path().to_owned()).unwrap();
        let id = String::from("native.shell");
        let dir = tmp.path().join("Programs/native/Shell");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Shell.exe"), "not an application").unwrap();
        assert!(c.find(&id).is_some());
        assert_eq!(c.resolve(&id, None).unwrap_err().kind(), io::ErrorKind::PermissionDenied);
        for cmd in [Command::Open { id:id.clone() }, Command::Link { id, enabled: true }] {
            assert_eq!(perform(&c, cmd).unwrap_err().kind(), io::ErrorKind::InvalidInput);
        }
    }
    #[test]
    fn reject_unknown_input() {
        for s in [
            r#"{"cmd":"shell_session","enabled":true,"args":["x"]}"#,
            r#"{"cmd":"connect"}"#,
            r#"{"cmd":"disconnect"}"#,
            r#"{"cmd":"exec","path":"test"}"#,
            r#"{"cmd":"open","id":"native.path","args":["x"]}"#,
        ] {
            assert!(serde_json::from_str::<Command>(s).is_err());
        }
    }
    #[test]
    #[cfg(feature = "owned-lifecycle-review")]
    fn read_only_review_refuses_all_pilot_app_actions() {
        let tmp = tempfile::tempdir().unwrap();
        let c = Catalog::new(tmp.path().to_path_buf()).unwrap();
        for (name, id) in [("Pack", "native.pack"), ("Shell", "native.shell")] {
            let folder = tmp.path().join("Programs/native").join(name);
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join(format!("{name}.exe")), []).unwrap();
            assert!(c.find(id).is_some());
            for cmd in [
                Command::Open { id: id.into() },
                Command::Folder { id: id.into() },
                Command::Link { id: id.into(), enabled: false },
            ] {
                assert!(perform(&c, cmd).is_err());
            }
            assert!(c.enabled(id));
            assert!(!tmp.path().join(format!("native/components/{id}.off")).exists());
        }
    }

    #[test]
    fn manage_without_launching() {
        let root = std::env::temp_dir().join(request(ID, Action::Hello {}).unwrap().request_id);
        let app = root.join("Programs/native/Run/Run.exe");
        std::fs::create_dir_all(app.parent().unwrap()).unwrap();
        std::fs::write(&app, []).unwrap();
        let c = Catalog::new(root.clone()).unwrap();
        let link = |enabled| Command::Link {
            id: "native.run".into(),
            enabled,
        };
        perform(&c, link(false)).unwrap();
        assert!(
            perform(
                &c,
                Command::Open {
                    id: "native.run".into()
                }
            )
            .is_err()
        );
        perform(&c, link(true)).unwrap();
        assert!(c.enabled("native.run"));
        assert!(app.is_file());
        std::fs::remove_dir_all(root).unwrap();
    }
}
