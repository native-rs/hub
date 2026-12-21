//! Optional version labels for installed components. Never execute uninstall strings: removal
//! runs the uninstaller found in the application's own folder, with arguments written here.
use native_contracts::runtime::Installation;
use std::{
    ffi::OsStr,
    io::{Read, Write},
    mem::size_of,
    os::windows::{ffi::OsStrExt, fs::MetadataExt},
    path::{Path, PathBuf},
    ptr::null_mut,
};
use windows_sys::{
    Win32::{Storage::FileSystem::*, System::Registry::*},
    w,
};

#[path = "shell_session.rs"]
mod shell_session;
pub(crate) use shell_session::{disable_shell, enable_shell};
pub fn shell_running(apps: &[Installation]) -> Option<bool> {
    let app = apps.iter().find(|app| app.id == "native.shell")?;
    shell_session::running(&app.executable)
}
fn wide(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain([0]).collect()
}

fn read_optional(key: &[u16], field: &str) -> std::io::Result<Option<String>> {
    use std::io::{Error, ErrorKind};
    let mut buffer = vec![0u16; 32768];
    let mut len = (buffer.len() * 2) as u32;
    let code = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            wide(OsStr::new(field)).as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut len,
        )
    };
    if code == 2 {
        return Ok(None);
    }
    if code != 0 {
        return Err(Error::from_raw_os_error(code as i32));
    }
    if !len.is_multiple_of(2) {
        return Err(ErrorKind::InvalidData.into());
    }
    let body = buffer
        .get(..len as usize / 2)
        .and_then(|u| u.strip_suffix(&[0]))
        .filter(|u| !u.contains(&0))
        .ok_or(ErrorKind::InvalidData)?;
    String::from_utf16(body)
        .map(Some)
        .map_err(|_| ErrorKind::InvalidData.into())
}

fn read(key: &[u16], field: &str) -> Option<String> {
    read_optional(key, field).ok().flatten()
}

/// Used only after a confirmed uninstall was launched. An inaccessible record is not gone.
pub(super) fn registration_absent(key: &[u16]) -> bool {
    use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND};
    use windows_sys::Win32::System::Registry::{HKEY, KEY_QUERY_VALUE, RegCloseKey, RegOpenKeyExW};
    let mut entry: HKEY = null_mut();
    let result = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            0,
            KEY_QUERY_VALUE,
            &mut entry,
        )
    };
    if result == 0 {
        unsafe { RegCloseKey(entry) };
    }
    matches!(result, ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND)
}

const PATH_ID: &str = "native.path";
const PATH_FULL_ARP: &str = "native.Path.Rebuilt.Preview";

fn uninstall_key(id: &str) -> Vec<u16> {
    let suffix = if id == "native.Path.Preview.Local" {
        ""
    } else {
        "_is1"
    };
    wide(OsStr::new(&format!(
        r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{id}{suffix}"
    )))
}

fn installed_version(exe: &Path, id: &str) -> Option<String> {
    let parent = exe.parent()?;
    let key = uninstall_key(id);
    let dir = read(&key, "InstallLocation")?;
    let location = Path::new(&dir);
    let matches = if id == PATH_FULL_ARP {
        location.join("current") == parent
    } else {
        location == parent
    };
    if !matches {
        return None;
    }
    let version = read(&key, "DisplayVersion")?;
    (!version.is_empty()
        && version.len() <= 32
        && version
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-+".contains(&b)))
    .then_some(version)
}

pub(super) fn file_version(path: &Path) -> Option<String> {
    let path = wide(path.as_os_str());
    // Read only the fixed version resource. No module is loaded for execution.
    unsafe {
        let size = GetFileVersionInfoSizeW(path.as_ptr(), null_mut());
        if !(1..=1048576).contains(&size) {
            return None;
        }
        let mut bytes = vec![0u32; (size as usize).div_ceil(4)];
        let block = bytes.as_mut_ptr().cast();
        if GetFileVersionInfoW(path.as_ptr(), 0, size, block) == 0 {
            return None;
        }
        let mut raw = null_mut();
        let mut len = 0;
        if VerQueryValueW(block, w!("\\"), &mut raw, &mut len) == 0
            || raw.is_null()
            || (len as usize) < size_of::<VS_FIXEDFILEINFO>()
        {
            return None;
        }
        let info = raw.cast::<VS_FIXEDFILEINFO>().read_unaligned();
        if info.dwSignature != 0xfeef04bd {
            return None;
        }
        let (hi, lo) = (info.dwProductVersionMS, info.dwProductVersionLS);
        Some(format!("{}.{}.{}", hi >> 16, hi & 65535, lo >> 16))
    }
}
fn keys(id: &str) -> &'static [&'static str] {
    match id {
        "native.path" => &[
            PATH_FULL_ARP,
            "native.Path",
            "native.Path.Preview.Setup",
            "native.Path.Preview.Local",
        ],
        "native.peek" => &["native.Peek.Preview"],
        "native.find" => &["native.Find.Preview"],
        "native.disk" => &["native.Disk.Preview"],
        "native.flow" => &["native.Flow", "native.Flow.Preview"],
        "native.pack" => &["native.Pack", "native.Pack.Preview"],
        "native.shell" => &["native.Shell"],
        "native.run" => &["native.Run", "native.Run.Preview"],
        "native.hub" => &["native.Hub", "native.Hub.Preview"],
        "native.clip" => &["Buffer.Clipboard", "native.Clip.Preview"],
        "native.srez" => &["native.Srez.Preview"],
        _ => &[],
    }
}
pub fn version(app: &Installation) -> Option<String> {
    keys(&app.id)
        .iter()
        .find_map(|id| installed_version(&app.executable, id))
        .or_else(|| {
            (app.id == "native.srez")
                .then(|| file_version(&app.executable))
                .flatten()
        })
}
#[path = "registered_removal.rs"]
mod registered_removal;
pub(crate) use registered_removal::{start_removal, uninstaller};

/// Only a native-setup receipt for this installed app needs the deferred file-cleanup wait.
pub(crate) fn sdk_cleanup_receipt(
    app: &Installation,
    program: &Path,
    args: &[&str],
) -> Option<PathBuf> {
    if args != ["/silent"] || program.file_name()? != "Uninstall.exe" {
        return None;
    }
    let folder = program.parent()?;
    let relative = app.executable.strip_prefix(folder).ok()?;
    let receipt = std::fs::File::open(program).ok()?;
    let manifest = crate::shell_package::read_manifest(&receipt, true)?;
    let relative_matches = |s: &str| Path::new(s) == relative;
    if manifest["id"].as_str()? != app.id
        || !relative_matches(manifest["exe"].as_str()?)
        || !manifest["files"]
            .as_array()?
            .iter()
            .filter_map(|s| s.as_str())
            .any(relative_matches)
    {
        return None;
    }
    let native_arp = manifest["arp"].as_str()?;
    let version = manifest["version"].as_str()?;
    for id in keys(&app.id) {
        let arp = if *id == "native.Path.Preview.Local" {
            id.to_string()
        } else {
            format!("{id}_is1")
        };
        if arp == native_arp
            && installed_version(&app.executable, id).as_deref() == Some(version)
            && read(&uninstall_key(id), "QuietUninstallString")?
                .eq_ignore_ascii_case(&format!("\"{}\" /silent", program.display()))
        {
            return Some(program.to_owned());
        }
    }
    None
}

/// Match only the approved official SDK installation, not merely its semver or catalog label.
/// Ok(None) means an older or independently packaged app, not a confirmed key state.
pub(crate) fn checked_binding_owner(
    app: &Installation,
    proof: &crate::runtime_binding::Proof,
) -> std::io::Result<Option<(std::fs::File, std::fs::File, std::fs::File)>> {
    use std::{
        fs,
        io::{ErrorKind, Read},
        os::windows::fs::OpenOptionsExt,
    };
    let short_key = proof
        .arp
        .strip_suffix("_is1")
        .ok_or(ErrorKind::InvalidData)?;
    let key = uninstall_key(short_key);
    if read_optional(&key, "DisplayVersion")?.as_deref() != Some(proof.version()) {
        return Ok(None);
    }
    let exe = &app.executable;
    if !shell_session::plain(exe)
        || exe.file_name().and_then(OsStr::to_str) != Some(proof.exe.as_str())
        || read_optional(&key, "Publisher")?.as_deref() != Some(proof.publisher.as_str())
        || installed_version(exe, short_key).as_deref() != Some(proof.version())
        || read_optional(&key, "DisplayIcon")?.as_deref() != exe.to_str()
    {
        return Err(ErrorKind::InvalidData.into());
    }
    let marker = PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or(ErrorKind::NotFound)?)
        .join("native/components")
        .join(format!("{}.path", app.id));
    if !shell_session::plain(&marker) {
        return Err(ErrorKind::InvalidData.into());
    }
    let keep_marker = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(marker)?;
    let mut registered_exe = String::new();
    (&keep_marker)
        .take(131073)
        .read_to_string(&mut registered_exe)?;
    if registered_exe.len() > 131072 || Path::new(registered_exe.trim_end()) != exe {
        return Err(ErrorKind::InvalidData.into());
    }
    let receipt = registered_removal::verified_sdk(app, &key).ok_or(ErrorKind::InvalidData)?;
    let keep_receipt = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&receipt)?;
    if registered_removal::verified_sdk(app, &key).as_deref() != Some(receipt.as_path()) {
        return Err(ErrorKind::InvalidData.into());
    }
    let keep_payload = crate::packages::check_file(exe, proof.exe_bytes, &proof.exe_sha256)?;
    Ok(Some((keep_marker, keep_receipt, keep_payload)))
}

fn pack_registered() -> bool {
    keys("native.pack")
        .iter()
        .any(|id| read(&uninstall_key(id), "InstallLocation").is_some())
}

pub fn target(
    catalog: &native_contracts::runtime::Catalog,
    id: &str,
) -> Option<crate::releases::Target> {
    use crate::releases::{Channel::*, Target};
    let (version, channel) = if id == "native.hub" {
        let exe = std::env::current_exe().ok()?;
        let channel = if installed_version(&exe, "native.Hub.Preview").is_some() {
            Preview
        } else if installed_version(&exe, "native.Hub").is_some() {
            Stable
        } else {
            return None;
        };
        (env!("CARGO_PKG_VERSION").to_string(), channel)
    } else {
        let Some(app) = catalog.find(id) else {
            if id == "native.shell" && !shell_session::clean_install() {
                return None;
            }
            if id == "native.pack" && pack_registered() {
                return None;
            }
            // Only official packages can be installed from the network.
            return crate::packages::ids()
                .iter()
                .any(|key| key == id)
                .then(|| Target {
                    id: id.into(),
                    version: "0.0.0".into(),
                    channel: crate::releases::Channel::for_fresh_install(id),
                });
        };
        if id == "native.shell" {
            shell_session::verified(&app)?;
        }
        let version = version(&app)?;
        let channel = match id {
            "native.path" => crate::releases::Channel::for_installed_path(
                installed_version(&app.executable, PATH_FULL_ARP).is_some(),
            ),
            _ if preview_key(id)
                .is_some_and(|key| installed_version(&app.executable, key).is_some()) =>
            {
                Preview
            }
            "native.pack"
                if version == "0.1.0"
                    && installed_version(&app.executable, "native.Pack").is_some() =>
            {
                if read(&uninstall_key("native.Pack.Preview"), "InstallLocation").is_some() {
                    return None;
                }
                LegacyPack
            }
            _ => Stable,
        };
        (version, channel)
    };
    crate::packages::number(&version)?;
    Some(Target {
        id: id.into(),
        version,
        channel,
    })
}

#[derive(Debug, PartialEq, Eq)]
pub struct PathSwitch {
    pub old_version: String,
    pub version: String,
    exe: PathBuf,
}

// The released full Path intentionally keeps another installation registered.
// Only recognise its own standard location, ARP key, marker and matching PE
// version. A random exe or arbitrary InstallLocation may not become active.
pub fn path_switch(catalog: &native_contracts::runtime::Catalog) -> Option<PathSwitch> {
    let old = catalog.find(PATH_ID)?;
    if installed_version(&old.executable, PATH_FULL_ARP).is_some() {
        return None;
    }
    let old_version = version(&old)?;
    let programs = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Programs");
    let root = programs.join("native Path Rebuilt Preview");
    let current = root.join("current");
    let exe = current.join("Path.exe");
    let marker = current.join("installed.path");
    use std::path::{Component, Prefix};
    if !matches!(exe.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)))
        || exe.components().any(|part| part == Component::ParentDir)
    {
        return None;
    }
    for p in [&programs, &root, &current, &exe, &marker] {
        let metadata = std::fs::symlink_metadata(p).ok()?;
        if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return None;
        }
    }
    let version = installed_version(&exe, PATH_FULL_ARP)?;
    if !exe.is_file()
        || !root.join("Uninstall.exe").is_file()
        || file_version(&exe).as_deref() != Some(version.as_str())
        || !crate::releases::path_switch_allowed(&old_version, false, &version)
    {
        return None;
    }
    let mut recipe = String::new();
    std::fs::File::open(marker)
        .ok()?
        .take(64)
        .read_to_string(&mut recipe)
        .ok()?;
    (recipe.trim() == "native.Path.Preview").then_some(PathSwitch {
        old_version,
        version,
        exe,
    })
}

// Called only after the user confirms the new launch target. Do not remove the
// old installation, transfer settings or change Windows shell associations.
pub fn switch_path(
    catalog: &native_contracts::runtime::Catalog,
    old_version: &str,
    version: &str,
) -> Result<(), &'static str> {
    let p = path_switch(catalog)
        .filter(|p| p.old_version == old_version && p.version == version)
        .ok_or("Установки Path изменились. Проверь каталог заново.")?;
    let marker_dir =
        PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("Не найдена папка native.")?)
            .join(r"native\components");
    save_path_marker(&marker_dir, &p.exe, || {
        path_switch(catalog).as_ref() == Some(&p)
    })
    .map_err(|_| "Не удалось переключить Path. Прежняя установка не изменена.")
}

fn save_path_marker(
    marker_dir: &Path,
    executable: &Path,
    still_current: impl FnOnce() -> bool,
) -> std::io::Result<()> {
    std::fs::create_dir_all(marker_dir)?;
    let mut file = tempfile::NamedTempFile::new_in(marker_dir)?;
    let path = executable.to_str().ok_or(std::io::ErrorKind::InvalidData)?;
    file.write_all(path.as_bytes())?;
    file.as_file().sync_all()?;
    // Do not replace a registration that changed while the button was open.
    if !still_current() {
        return Err(std::io::ErrorKind::InvalidData.into());
    }
    file.persist(marker_dir.join("native.path.path"))?;
    Ok(())
}

fn preview_key(id: &str) -> Option<&'static str> {
    match id {
        "native.peek" => Some("native.Peek.Preview"),
        "native.find" => Some("native.Find.Preview"),
        "native.disk" => Some("native.Disk.Preview"),
        "native.run" => Some("native.Run.Preview"),
        "native.pack" => Some("native.Pack.Preview"),
        "native.srez" => Some("native.Srez.Preview"),
        "native.clip" => Some("native.Clip.Preview"),
        "native.flow" => Some("native.Flow.Preview"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn version_resource() {
        let system = std::env::var_os("SystemRoot").unwrap();
        assert!(file_version(&Path::new(&system).join("System32/kernel32.dll")).is_some());
        assert!(file_version(Path::new("missing-version-file.exe")).is_none());
    }
    #[test]
    fn path_switch_refusal_leaves_the_marker_and_both_installs_unchanged() {
        let temp = tempfile::tempdir().unwrap();
        let marker = temp.path().join("native.path.path");
        let old = temp.path().join("old/Path.exe");
        let full = temp.path().join("current/Path.exe");
        for exe in [&old, &full] {
            std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
            std::fs::write(exe, "fixture").unwrap();
        }
        std::fs::write(&marker, old.to_str().unwrap()).unwrap();

        assert!(save_path_marker(temp.path(), &full, || false).is_err());
        assert_eq!(
            std::fs::read_to_string(&marker).unwrap(),
            old.to_str().unwrap()
        );
        save_path_marker(temp.path(), &full, || true).unwrap();
        assert_eq!(
            std::fs::read_to_string(&marker).unwrap(),
            full.to_str().unwrap()
        );
        for exe in [old, full] {
            assert_eq!(std::fs::read_to_string(exe).unwrap(), "fixture");
        }
    }

    #[test]
    #[ignore = "requires the installed Hub fixture"]
    fn hub_setup_version() {
        let app = native_contracts::runtime::Catalog::current()
            .unwrap()
            .find("native.hub")
            .unwrap();
        assert_eq!(version(&app).as_deref(), Some(env!("CARGO_PKG_VERSION")));
        assert!(installed_version(&std::env::temp_dir().join("Hub.exe"), "native.Hub").is_none());
    }
}

#[cfg(test)]
#[path = "tests/real_run_removal.rs"]
mod real_run_removal;
