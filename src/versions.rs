//! Optional version labels for installed components. Never execute uninstall strings: removal
//! runs the uninstaller found in the application's own folder, with arguments written here.
use native_contracts::runtime::Installation;
use std::{ffi::OsStr, mem::size_of, os::windows::ffi::OsStrExt, path::Path, ptr::null_mut};
use windows_sys::{
    Win32::{Storage::FileSystem::*, System::Registry::*},
    w,
};

fn wide(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain([0]).collect()
}

fn read_in(hive: HKEY, key: &[u16], field: &str) -> Option<String> {
    let mut buffer = vec![0u16; 32768];
    let mut len = (buffer.len() * 2) as u32;
    // The buffer has room for len bytes, and both inputs end in NUL.
    if unsafe {
        RegGetValueW(
            hive,
            key.as_ptr(),
            wide(OsStr::new(field)).as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut len,
        )
    } != 0
    {
        return None;
    }
    let units = buffer.get(..(len as usize / 2))?;
    String::from_utf16(units.strip_suffix(&[0])?).ok()
}

fn read(key: &[u16], field: &str) -> Option<String> {
    read_in(HKEY_CURRENT_USER, key, field)
}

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
    let matches = if id == "native.Path.Rebuilt.Preview" {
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

fn file_version(path: &Path) -> Option<String> {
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
            "native.Path",
            "native.Path.Rebuilt.Preview",
            "native.Path.Preview.Setup",
            "native.Path.Preview.Local",
        ],
        "native.peek" => &["native.Peek.Preview"],
        "native.find" => &["native.Find.Preview"],
        "native.disk" => &["native.Disk.Preview"],
        "native.flow" => &["native.Flow", "native.Flow.Preview"],
        "native.pack" => &["native.Pack", "native.Pack.Preview"],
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
        .or_else(|| (app.id == "native.srez").then(|| file_version(&app.executable)).flatten())
}
/// The uninstaller of an installation that Hub can remove without a wizard, with its arguments.
/// It is the program beside the executable Hub already starts, and only when Windows has that
/// folder registered as the installation of this application: the shared native. setup
/// (`Uninstall.exe`) or the earlier Inno Setup wizard (`unins000.exe`). Hub itself is not offered.
pub fn uninstaller(app: &Installation) -> Option<(std::path::PathBuf, Vec<String>)> {
    if app.id == "native.hub" {
        return None;
    }
    let parent = app.executable.parent()?;
    let texts = |arguments: &[&str]| arguments.iter().map(|a| a.to_string()).collect();
    let Some(id) = keys(&app.id)
        .iter()
        .find(|id| installed_version(&app.executable, id).is_some())
    else {
        // Srez before Preview was a Windows Installer package: Windows removes it by its code.
        // Per-machine (HKLM) packages need /qb so Windows can show the UAC prompt instead of failing silently.
        let (code, per_machine) = (app.id == "native.srez").then(|| package(parent)).flatten()?;
        let system = std::env::var_os("SystemRoot")?;
        let program = Path::new(&system).join("System32").join("msiexec.exe");
        let ui = if per_machine { "/qb" } else { "/qn" };
        return Some((program, texts(&["/x", &code, ui, "/norestart"])));
    };
    // Path Rebuilt keeps its program one folder below the installation.
    let folder = if *id == "native.Path.Rebuilt.Preview" {
        parent.parent()?
    } else {
        parent
    };
    let own = folder.join("Uninstall.exe");
    if own.is_file() {
        // Both native-setup and earlier NSIS packages use Uninstall.exe. native-setup writes
        // QuietUninstallString and closes a running program; NSIS needs /S (case-sensitive).
        let args: &[&str] = if read(&uninstall_key(id), "QuietUninstallString").is_some() {
            &["/silent"]
        } else {
            &["/S"]
        };
        return Some((own, texts(args)));
    }
    let inno = folder.join("unins000.exe");
    inno.is_file()
        .then(|| (inno, texts(&["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"])))
}
/// The product code of the Windows Installer package "Srez" installed into this folder, and
/// whether it is registered per-machine (HKLM). Only a key that is a code in braces is taken,
/// and nothing but that name is read from it.
fn package(folder: &Path) -> Option<(String, bool)> {
    package_in(HKEY_CURRENT_USER, folder)
        .map(|code| (code, false))
        .or_else(|| package_in(HKEY_LOCAL_MACHINE, folder).map(|code| (code, true)))
}
fn package_in(hive: HKEY, folder: &Path) -> Option<String> {
    const ROOT: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";
    let mut root = null_mut();
    // The key name ends in NUL and the handle is closed below.
    if unsafe {
        RegOpenKeyExW(hive, wide(OsStr::new(ROOT)).as_ptr(), 0, KEY_READ, &mut root)
    } != 0
    {
        return None;
    }
    let mut found = None;
    for index in 0.. {
        let mut name = [0u16; 64];
        let mut len = name.len() as u32;
        // The buffer has room for len units.
        let code = unsafe {
            RegEnumKeyExW(
                root,
                index,
                name.as_mut_ptr(),
                &mut len,
                null_mut(),
                null_mut(),
                null_mut(),
                null_mut(),
            )
        };
        if code == 259 {
            break; // ERROR_NO_MORE_ITEMS
        }
        if code != 0 {
            continue; // a longer name is not a product code
        }
        let Ok(name) = String::from_utf16(&name[..len as usize]) else { continue };
        let b = name.as_bytes();
        let coded = b.len() == 38
            && b[0] == b'{'
            && b[37] == b'}'
            && b[1..37].iter().enumerate().all(|(i, c)| {
                if matches!(i, 8 | 13 | 18 | 23) { *c == b'-' } else { c.is_ascii_hexdigit() }
            });
        if !coded {
            continue;
        }
        let key = wide(OsStr::new(&format!(r"{ROOT}\{name}")));
        let here = read_in(hive, &key, "InstallLocation")
            .is_some_and(|dir| Path::new(dir.trim_end_matches('\\')) == folder);
        if here && read_in(hive, &key, "DisplayName").as_deref() == Some("Srez") {
            found = Some(name);
            break;
        }
    }
    // The handle was opened above.
    unsafe { RegCloseKey(root) };
    found
}
fn current_key(id: &str) -> Option<&'static str> {
    match id {
        "native.path" => Some("native.Path.Rebuilt.Preview"),
        "native.hub" => Some("native.Hub.Preview"),
        _ => preview_key(id),
    }
}
/// The uninstaller of an installation from before Preview/Rebuilt, which the current build replaces.
pub fn former(app: &Installation) -> Option<(std::path::PathBuf, Vec<String>)> {
    let key = current_key(&app.id)?;
    if installed_version(&app.executable, key).is_some() {
        return None;
    }
    uninstaller(app)
}
/// The uninstaller of a Stable Hub installation (`native.Hub`) being replaced by Preview Hub.
pub fn former_hub() -> Option<(std::path::PathBuf, Vec<String>, std::path::PathBuf)> {
    let exe = std::env::current_exe().ok()?;
    if installed_version(&exe, "native.Hub.Preview").is_some()
        || installed_version(&exe, "native.Hub").is_none()
    {
        return None;
    }
    let folder = exe.parent()?;
    let own = folder.join("Uninstall.exe");
    let (program, arguments) = if own.is_file() {
        let args: &[&str] = if read(&uninstall_key("native.Hub"), "QuietUninstallString").is_some() {
            &["/silent"]
        } else {
            &["/S"]
        };
        (own, args.iter().map(|s| (*s).to_owned()).collect())
    } else {
        let inno = folder.join("unins000.exe");
        inno.is_file().then(|| {
            (
                inno,
                ["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"]
                    .iter()
                    .map(|s| (*s).to_owned())
                    .collect(),
            )
        })?
    };
    Some((program, arguments, exe))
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
            Former
        } else {
            return None;
        };
        (env!("CARGO_PKG_VERSION").to_string(), channel)
    } else {
        let Some(app) = catalog.find(id) else {
            // Only official packages can be installed from the network.
            let channel = if id == "native.path" { Rebuilt } else { Preview };
            return crate::packages::ids().iter().any(|key| key == id).then(|| Target {
                id: id.into(), version: "0.0.0".into(), channel,
            });
        };
        let version = version(&app)?;
        let channel = match id {
            "native.path"
                if installed_version(&app.executable, "native.Path.Rebuilt.Preview").is_some() =>
            {
                Rebuilt
            }
            "native.path" => Legacy,
            _ if preview_key(id)
                .is_some_and(|key| installed_version(&app.executable, key).is_some()) =>
            {
                Preview
            }
            // Every current build of these is a Preview one: the earlier installation moves to it.
            "native.flow" | "native.run" | "native.pack" | "native.clip" | "native.srez" => Former,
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
