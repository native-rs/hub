//! Shell is optional, never launched by discovery or treated as an autorun link.
//! Commands target the installation, not an arbitrary matching title or process.
use super::{installed_version, read, uninstall_key};
use native_contracts::runtime::{Catalog, Installation};
use std::{
    ffi::OsString,
    fs::{self, File},
    io::Read,
    os::windows::{
        ffi::OsStringExt,
        fs::{MetadataExt, OpenOptionsExt},
    },
    path::{Component, Path, PathBuf, Prefix},
    process::Command,
    ptr::null,
    time::{Duration, Instant},
};
use windows_sys::{
    Win32::{
        Foundation::CloseHandle, Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT,
        System::Threading::*, UI::WindowsAndMessaging::*,
    },
    w,
};
const INVALID: &str =
    "Не удалось подтвердить установку Shell. Проверь «Установленные приложения» Windows.";

pub(super) fn plain(path: &Path) -> bool {
    matches!(path.components().next(),Some(Component::Prefix(prefix)) if matches!(prefix.kind(),Prefix::Disk(_)))
        && path.is_absolute()
        && !path.components().any(|c| matches!(c, Component::ParentDir))
        && path.ancestors().all(|p| {
            fs::symlink_metadata(p)
                .is_ok_and(|m| m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0)
        })
        && path.is_file()
}

fn marker() -> Option<PathBuf> {
    Some(
        PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
            .join(r"native\components\native.shell.path"),
    )
}

pub(super) fn clean_install() -> bool {
    read(&uninstall_key("native.Shell"), "InstallLocation").is_none()
        && marker().is_some_and(|p| matches!(p.try_exists(), Ok(false)))
}

pub(super) fn verified(app: &Installation) -> Option<File> {
    let exe = &app.executable;
    if app.id != "native.shell" || exe.file_name()? != "Shell.exe" || !plain(exe) {
        return None;
    }
    let version = installed_version(exe, "native.Shell")?;
    let marker = marker()?;
    let uninstall = exe.parent()?.join("Uninstall.exe");
    if !plain(&marker)
        || !plain(&uninstall)
        || read(&uninstall_key("native.Shell"), "QuietUninstallString").is_none()
    {
        return None;
    }
    let mut path = String::new();
    File::open(marker)
        .ok()?
        .take(131073)
        .read_to_string(&mut path)
        .ok()?;
    if path.len() > 131072 || Path::new(path.trim_start_matches('\u{feff}').trim_end()) != exe {
        return None;
    }
    let receipt = File::open(uninstall).ok()?;
    if !crate::shell_package::matches(&receipt, &version, true) {
        return None;
    }
    fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(exe)
        .ok()
}

// Read-only state for the button. Even a matching window is never sent a message.
pub(super) fn running(exe: &Path) -> Option<bool> {
    unsafe {
        let hwnd = FindWindowW(w!("NativeShellRunningWindowsPreview01"), null());
        if hwnd.is_null() {
            return Some(false);
        }
        let mut pid = 0;
        if GetWindowThreadProcessId(hwnd, &mut pid) == 0 || pid == 0 {
            return None;
        }
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let mut path = vec![0u16; 32768];
        let mut len = path.len() as u32;
        let ok = QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut len);
        CloseHandle(process);
        (ok != 0 && PathBuf::from(OsString::from_wide(&path[..len as usize])) == exe)
            .then_some(true)
    }
}

pub(crate) fn enable_shell(c: &Catalog) -> Result<&'static str, &'static str> {
    let app = c.find("native.shell").ok_or(INVALID)?;
    let _hold = verified(&app).ok_or(INVALID)?;
    match running(&app.executable) {
        Some(true) => return Ok("Shell уже включён"),
        None => return Err("Закрой другую копию Shell"),
        Some(false) => {}
    }
    let mut child = Command::new(&app.executable)
        .arg("--enable")
        .spawn()
        .map_err(|_| INVALID)?;
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(5) {
        if running(&app.executable) == Some(true) {
            return Ok("Shell включён до выхода из сеанса");
        }
        if !matches!(child.try_wait(), Ok(None)) {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err("Не удалось подтвердить запуск Shell")
}

pub(crate) fn disable_shell(c: &Catalog) -> Result<(), &'static str> {
    let app = c.find("native.shell").ok_or(INVALID)?;
    let _hold = verified(&app).ok_or(INVALID)?;
    if running(&app.executable).is_none() {
        return Err("Закрой другую копию Shell");
    }
    let mut child = Command::new(&app.executable)
        .arg("--disable")
        .spawn()
        .map_err(|_| INVALID)?;
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(7) {
        match child.try_wait() {
            Ok(Some(s)) if s.success() && running(&app.executable) == Some(false) => return Ok(()),
            Ok(None) => std::thread::sleep(Duration::from_millis(100)),
            _ => break,
        }
    }
    Err("Не удалось отключить Shell. Закрой панель и повтори.")
}
