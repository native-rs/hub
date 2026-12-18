//! Test only: exact Hub source loaded by path; no desktop app or installer.
#![cfg(windows)]
#![allow(dead_code)]
#[path = "../../../src/packages.rs"]
mod packages;
#[path = "../../../src/releases.rs"]
mod releases;
#[path = "../../../src/shell_package.rs"]
mod shell_package;
#[path = "../../../src/versions.rs"]
mod versions;

#[cfg(test)]
mod tests {
    use super::{
        releases::{self, Channel},
        versions,
    };
    use native_contracts::runtime::Catalog;
    use serde_json::{Value, json};
    use std::{ffi::OsStr, fs, os::windows::ffi::OsStrExt, path::Path, ptr::null_mut};
    use windows_sys::Win32::System::Registry::*;
    const ARP_BASE: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";
    const APPS: [(&str, &str, &str, &str); 3] = [
        (
            "peek",
            "Peek",
            "file.preview",
            include_str!("../fixtures/peek.json"),
        ),
        (
            "find",
            "Find",
            "folder.search",
            include_str!("../fixtures/find.json"),
        ),
        (
            "disk",
            "Disk",
            "folder.analyze",
            include_str!("../fixtures/disk.json"),
        ),
    ];
    fn wide(s: &OsStr) -> Vec<u16> {
        s.encode_wide().chain([0]).collect()
    }
    // Redirect HKCU for this test process only. Rust tests touching the overridden root
    // are serialized; CI uses an isolated disposable hosted process and never starts a child.
    struct Sandbox {
        handle: HKEY,
        path: Vec<u16>,
    }
    impl Sandbox {
        fn new() -> Self {
            assert_eq!(std::env::var("NATIVE_HUB_HOSTED_QA").as_deref(), Ok("1"));
            let path = wide(OsStr::new(&format!(
                r"Software\native-hub-inspection-fixture-{}",
                std::process::id()
            )));
            let mut handle = null_mut();
            let mut disposition = 0;
            unsafe {
                assert_eq!(
                    RegCreateKeyExW(
                        HKEY_CURRENT_USER,
                        path.as_ptr(),
                        0,
                        std::ptr::null(),
                        REG_OPTION_VOLATILE,
                        KEY_ALL_ACCESS,
                        std::ptr::null(),
                        &mut handle,
                        &mut disposition
                    ),
                    0
                );
                assert_eq!(disposition, REG_CREATED_NEW_KEY);
                assert_eq!(RegOverridePredefKey(HKEY_CURRENT_USER, handle), 0);
            }
            Self { handle, path }
        }
        fn key(&self, name: &str) -> Key {
            let path = wide(OsStr::new(&format!(
                r"{ARP_BASE}\native.{name}.Preview_is1"
            )));
            let mut handle = null_mut();
            unsafe {
                assert_eq!(
                    RegCreateKeyExW(
                        self.handle,
                        path.as_ptr(),
                        0,
                        std::ptr::null(),
                        REG_OPTION_VOLATILE,
                        KEY_ALL_ACCESS,
                        std::ptr::null(),
                        &mut handle,
                        null_mut()
                    ),
                    0
                );
            }
            Key(handle)
        }
    }
    impl Drop for Sandbox {
        fn drop(&mut self) {
            unsafe {
                assert_eq!(RegOverridePredefKey(HKEY_CURRENT_USER, null_mut()), 0);
                RegCloseKey(self.handle);
                assert_eq!(RegDeleteTreeW(HKEY_CURRENT_USER, self.path.as_ptr()), 0);
            }
        }
    }
    struct Key(HKEY);
    impl Key {
        fn set(&self, name: &str, value: &OsStr) {
            let name = wide(OsStr::new(name));
            let data = wide(value);
            let ret = unsafe {
                RegSetValueExW(
                    self.0,
                    name.as_ptr(),
                    0,
                    REG_SZ,
                    data.as_ptr().cast(),
                    (data.len() * 2) as u32,
                )
            };
            assert_eq!(ret, 0);
        }
    }
    impl Drop for Key {
        fn drop(&mut self) {
            unsafe {
                RegCloseKey(self.0);
            }
        }
    }
    fn future_fixture(canonical: bool) -> Vec<u8> {
        let kind = if canonical { "Preview" } else { "QA" };
        let assets: Vec<_> = APPS
            .iter()
            .enumerate()
            .map(|(i, (_, name, _, _))| {
                json!({
                    "name":format!("{name}-{kind}-Setup-0.1.1-x64.exe"),
                    "id":111_u64+i as u64, "state":"uploaded","size":10_u64,
                    "digest":format!("sha256:{}","1".repeat(64)),
                })
            })
            .collect();
        let data = include_str!("../../../src/testdata/path-releases.json");
        let mut feed: Vec<Value> = serde_json::from_str(data).unwrap();
        feed.insert(
            0,
            json!({"tag_name":"light-v0.3.6","draft":false,"prerelease":false,"assets":assets}),
        );
        serde_json::to_vec(&feed).unwrap()
    }
    fn write_manifest(dir: &Path, version: &str, original: &str) {
        let mut data: Value = serde_json::from_str(original).unwrap();
        data["version"] = json!(version);
        fs::write(dir.join("native.json"), serde_json::to_vec(&data).unwrap()).unwrap();
    }
    fn assert_offer(target: &releases::Target, feed: &[u8], name: &str, v: &str, fresh: bool) {
        let offer = releases::select_for_qa(target, feed)
            .unwrap()
            .expect("exact supported name should yield offer");
        assert_eq!(offer.name, format!("{name}-Preview-Setup-{v}-x64.exe"));
        assert_eq!(offer.version, v);
        assert_eq!((offer.fresh, offer.migration), (fresh, false));
    }
    #[test]
    fn exact_companion_inspection_matrix() {
        let arp = Sandbox::new();
        let temp = tempfile::Builder::new()
            .prefix("native-inspection-")
            .tempdir()
            .unwrap();
        let c = Catalog::new(temp.path().to_owned()).unwrap();
        let available = future_fixture(true);
        let wrong_names = future_fixture(false);
        for (slug, name, intent, manifest) in APPS {
            let id = format!("native.{slug}");
            let clean = versions::target(&c, &id).unwrap();
            assert_eq!(
                (&*clean.version, clean.channel),
                ("0.0.0", Channel::Preview)
            );
            assert_offer(&clean, &available, name, "0.1.1", true);
            assert_offer(&clean, &wrong_names, name, "0.1.0", true);
            let dir = temp.path().join("Programs/native/apps").join(slug);
            fs::create_dir_all(&dir).unwrap();
            let exe = dir.join(format!("{slug}.exe"));
            let un = dir.join("Uninstall.exe");
            fs::write(&exe, b"inert text, not an executable").unwrap();
            fs::write(&un, b"inert text, not an uninstaller").unwrap();
            write_manifest(&dir, "0.1.0", manifest);
            let key = arp.key(name);
            key.set("DisplayVersion", OsStr::new("0.1.0"));
            key.set("InstallLocation", dir.as_os_str());
            // Only presence of the historical quiet field determines known SDK/NSIS switch.
            // Values are inert; no test invokes a path or executes anything from ARP.
            let legacy = c.find(&id).unwrap();
            assert_eq!(legacy.executable, exe);
            assert_eq!(legacy.actions, &[intent]);
            assert_eq!(versions::version(&legacy).as_deref(), Some("0.1.0"));
            let (path, args) = versions::uninstaller(&legacy).unwrap();
            assert_eq!((path, args), (un.clone(), &["/S"][..]));
            let target = versions::target(&c, &id).unwrap();
            assert_eq!(
                (&*target.version, target.channel),
                ("0.1.0", Channel::Preview)
            );
            assert_offer(&target, &available, name, "0.1.1", false);
            assert!(
                releases::select_for_qa(&target, &wrong_names[..])
                    .unwrap()
                    .is_none()
            );

            c.set_enabled(&id, false).unwrap();
            let disabled = c.find(&id).unwrap();
            assert!(!disabled.enabled);
            assert!(disabled.actions.is_empty());
            assert_eq!(versions::target(&c, &id), Some(target.clone()));
            assert_eq!(versions::uninstaller(&disabled).unwrap().1, &["/S"]);
            c.set_enabled(&id, true).unwrap();

            key.set("QuietUninstallString", OsStr::new("inert-marker"));
            key.set("DisplayVersion", OsStr::new("0.1.1"));
            write_manifest(&dir, "0.1.1", manifest);
            let installed = c.find(&id).unwrap();
            assert_eq!(versions::version(&installed).as_deref(), Some("0.1.1"));
            let (path, args) = versions::uninstaller(&installed).unwrap();
            assert_eq!((path, args), (un, &["/silent"][..]));
            let target = versions::target(&c, &id).unwrap();
            assert_eq!(
                (&*target.version, target.channel),
                ("0.1.1", Channel::Preview)
            );
            assert!(
                releases::select_for_qa(&target, &available[..])
                    .unwrap()
                    .is_none()
            );

            key.set(
                "InstallLocation",
                temp.path().join("wrong-location").as_os_str(),
            );
            assert!(versions::version(&installed).is_none());
            assert!(versions::uninstaller(&installed).is_none());
            assert!(versions::target(&c, &id).is_none());
            println!(
                "{name}: clean 0.1.1 offer; 0.1.0 -> 0.1.1; /S -> /silent; disabled remains manageable; stale ARP refused"
            );
        }
    }

    #[test]
    fn known_registration_never_falls_through_to_fresh_on_incomplete_discovery() {
        let arp = Sandbox::new();
        let temp = tempfile::Builder::new()
            .prefix("native-inspection-")
            .tempdir()
            .unwrap();
        let catalog = Catalog::new(temp.path().to_owned()).unwrap();
        for (slug, name, _, manifest) in APPS {
            let id = format!("native.{slug}");
            let dir = temp.path().join("Programs/native/apps").join(slug);
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join(format!("{slug}.exe")), b"inert text").unwrap();
            // The identical incomplete layout is fresh only before the known ARP key exists.
            assert_eq!(versions::target(&catalog, &id).unwrap().version, "0.0.0");
            let key = arp.key(name);
            assert!(versions::target(&catalog, &id).is_none());
            key.set("DisplayVersion", OsStr::new("0.1.0"));
            key.set("InstallLocation", dir.as_os_str());
            assert!(catalog.find(&id).is_none());
            assert!(versions::target(&catalog, &id).is_none());
            fs::write(dir.join("native.json"), b"not a manifest").unwrap();
            assert!(versions::target(&catalog, &id).is_none());
            write_manifest(&dir, "0.1.0", manifest);
            assert_eq!(versions::target(&catalog, &id).unwrap().version, "0.1.0");
            println!(
                "{name}: known ARP blocks fresh offer for missing/malformed manifest; healthy detection unchanged"
            );
        }
    }
}
