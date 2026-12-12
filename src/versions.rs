//! Optional version labels for installed components. Never execute uninstall strings.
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

fn installed_version(exe: &Path, id: &str) -> Option<String> {
    let parent = exe.parent()?;
    let suffix = if id == "native.Path.Preview.Local" {
        ""
    } else {
        "_is1"
    };
    let key = wide(OsStr::new(&format!(
        r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{id}{suffix}"
    )));
    let dir = read(&key, "InstallLocation")?;
    if Path::new(&dir) != parent {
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
pub fn version(app: &Installation) -> Option<String> {
    let ids: &[&str] = match app.id.as_str() {
        "native.path" => &[
            "native.Path",
            "native.Path.Preview.Setup",
            "native.Path.Preview.Local",
        ],
        "native.flow" => &["native.Flow", "native.Flow.Preview"],
        "native.pack" => &["native.Pack"],
        "native.run" => &["native.Run"],
        "native.hub" => &["native.Hub"],
        "native.clip" => &["Buffer.Clipboard"],
        "native.srez" => return file_version(&app.executable),
        _ => return None,
    };
    ids.iter()
        .find_map(|id| installed_version(&app.executable, id))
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
