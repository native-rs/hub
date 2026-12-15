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

fn read(key: &[u16], field: &str) -> Option<String> {
    let mut buffer = vec![0u16; 32768];
    let mut len = (buffer.len() * 2) as u32;
    // The buffer has room for len bytes, and both inputs end in NUL.
    if unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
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
pub fn uninstaller(app: &Installation) -> Option<(std::path::PathBuf, &'static [&'static str])> {
    if app.id == "native.hub" {
        return None;
    }
    let parent = app.executable.parent()?;
    let id = keys(&app.id)
        .iter()
        .find(|id| installed_version(&app.executable, id).is_some())?;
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
        let args: &'static [&'static str] = if read(&uninstall_key(id), "QuietUninstallString").is_some() {
            &["/silent"]
        } else {
            &["/S"]
        };
        return Some((own, args));
    }
    let inno = folder.join("unins000.exe");
    inno.is_file()
        .then_some((inno, &["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"]))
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
            // Only official packages can be installed from the network.
            return crate::packages::ids().iter().any(|key| key == id).then(|| Target {
                id: id.into(), version: "0.0.0".into(), channel: crate::releases::Channel::for_fresh_install(id),
            });
        };
        let version = version(&app)?;
        let channel = match id {
            "native.path"
                if installed_version(&app.executable, "native.Path.Rebuilt.Preview").is_some() =>
            {
                Rebuilt
            }
            "native.path" if installed_version(&app.executable, "native.Path.Preview.Local").is_some() => Preview,
            "native.path" if installed_version(&app.executable, "native.Path").is_none() => Legacy,
            _ if preview_key(id)
                .is_some_and(|key| installed_version(&app.executable, key).is_some()) =>
            {
                Preview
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
