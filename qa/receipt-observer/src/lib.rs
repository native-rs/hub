//! Test fixture only. No installer is run or read from a real install. All files created by
//! the tests, even ones whose fixed names end in .exe, contain inert ASCII strings, not PE.
#[cfg(all(test, windows))]
#[path = "../../../src/remove_receipt.rs"]
mod receipt;
#[cfg(all(test, windows))]
mod test {
    use super::receipt::{self, Component, Inventory, Match, Observation};
    use sha2::{Digest, Sha256};
    use std::{
        fs::{self, File, OpenOptions},
        io::{self, Read},
        mem::MaybeUninit,
        os::windows::{
            fs::{OpenOptionsExt, symlink_dir, symlink_file},
            io::AsRawHandle,
        },
        path::{Path, PathBuf},
        sync::atomic::{AtomicU64, Ordering},
    };
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT,
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
        GetFileInformationByHandle,
    };
    const DATA: &[u8] = b"synthetic authorized executable bytes";
    const GEN: [u8; 16] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15];
    const NS: &str = ".native-remove";
    fn digest(bytes: &[u8]) -> [u8; 32] {
        Sha256::digest(bytes).into()
    }
    fn reject() -> io::Error {
        io::Error::other("unverified object")
    }
    // Read through the very handle used for identity metadata. Deny reparse nodes and aliased
    // regular files. This is rooted in a private synthetic temp fixture, not a production root proof.
    struct Node {
        file: File,
        id: (u32, u64),
    }
    fn node(path: &Path, dir: bool) -> io::Result<Node> {
        let file = OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)?;
        let mut info = MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::uninit();
        // SAFETY: the File owns a valid handle and Win32 fills the entire info on success.
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), info.as_mut_ptr()) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let info = unsafe { info.assume_init() };
        if info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
            || (info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0) != dir
            || (!dir && info.nNumberOfLinks != 1)
        {
            return Err(reject());
        }
        Ok(Node {
            file,
            id: (
                info.dwVolumeSerialNumber,
                (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow),
            ),
        })
    }
    fn read_identity(mut n: Node) -> io::Result<[u8; 32]> {
        let mut hash = Sha256::new();
        let mut b = [0; 4096];
        loop {
            match n.file.read(&mut b)? {
                0 => return Ok(hash.finalize().into()),
                k => hash.update(&b[..k]),
            }
        }
    }
    fn wire(id: Component, generation: [u8; 16], hash: [u8; 32]) -> Vec<u8> {
        [
            b"NATIVE-REMOVE\0".as_slice(),
            &[1, id as u8],
            &generation,
            &hash,
        ]
        .concat()
    }
    fn current() -> Inventory {
        Inventory::Current {
            component: Component::Peek,
            generation: GEN,
            digest: digest(DATA),
        }
    }
    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let dir = std::env::temp_dir().join(format!(
                "native-hub-inert-witness-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&dir).unwrap();
            Self(dir)
        }
        fn good(&self) -> (PathBuf, PathBuf, PathBuf) {
            let ns = self.0.join(NS);
            let gendir = ns.join("g-000102030405060708090a0b0c0d0e0f");
            fs::create_dir_all(&gendir).unwrap();
            let exe = gendir.join("Uninstall.exe");
            fs::write(&exe, DATA).unwrap();
            let rec = ns.join("active");
            fs::write(&rec, wire(Component::Peek, GEN, digest(DATA))).unwrap();
            (rec, gendir, exe)
        }
        fn id(&self) -> (u32, u64) {
            node(&self.0, true).unwrap().id
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    #[derive(Copy, Clone)]
    enum LegacyName {
        Own,
        Inno,
    }
    impl LegacyName {
        fn name(self) -> &'static str {
            match self {
                Self::Own => "Uninstall.exe",
                Self::Inno => "unins000.exe",
            }
        }
    }
    /// Returns only an observation. There is deliberately no function to execute a path.
    fn observe(dir: &Path, root_id: (u32, u64), legacy: Option<LegacyName>) -> Observation {
        let verified = (|| -> io::Result<Observation> {
            let root = node(dir, true)?;
            if root.id != root_id {
                return Err(reject());
            }
            let ns_path = dir.join(NS);
            let ns = match node(&ns_path, true) {
                Ok(n) => n,
                Err(e) if e.kind() == io::ErrorKind::NotFound => {
                    let name = legacy.ok_or_else(reject)?;
                    let old = node(&dir.join(name.name()), false)?;
                    if old.id.0 != root.id.0 || read_identity(old)? != digest(DATA) {
                        return Err(reject());
                    }
                    return Ok(Observation::Absent);
                }
                Err(e) => return Err(e),
            };
            let record = node(&ns_path.join("active"), false)?;
            let rec = receipt::read(Component::Peek, &record.file).map_err(|_| reject())?;
            let gen_path = ns_path.join(rec.generation_leaf());
            let generation = node(&gen_path, true)?;
            let exe = node(&gen_path.join("Uninstall.exe"), false)?;
            let ids = [root.id, ns.id, record.id, generation.id, exe.id];
            if ids.iter().any(|id| id.0 != root.id.0)
                || ids.iter().enumerate().any(|(i, id)| ids[..i].contains(id))
                || read_identity(exe)? != digest(DATA)
            {
                return Err(reject());
            }
            Ok(Observation::Parsed(rec))
        })();
        verified.unwrap_or(Observation::Unverified)
    }
    fn check(f: &Fixture, inv: &Inventory, name: Option<LegacyName>) -> Match {
        receipt::classify(Component::Peek, inv, observe(&f.0, f.id(), name))
    }
    #[test]
    fn known_static_generation_matches_only_metadata() {
        let f = Fixture::new();
        f.good();
        assert_eq!(check(&f, &current(), None), Match::MetadataMatchOnly);
        assert!(Component::from_catalog_id("native.unknown").is_none());
        assert_eq!(check(&f, &Inventory::Unknown, None), Match::Refuse);
        let other = Fixture::new();
        other.good();
        assert_eq!(
            receipt::classify(Component::Peek, &current(), observe(&other.0, f.id(), None)),
            Match::Refuse
        );
    }
    #[test]
    fn fixed_legacy_names_preserved_only_when_namespace_absent() {
        for name in [LegacyName::Own, LegacyName::Inno] {
            let f = Fixture::new();
            let legacy = Inventory::Legacy(Component::Peek);
            let file = f.0.join(name.name());
            assert_eq!(check(&f, &legacy, Some(name)), Match::Refuse);
            fs::write(&file, DATA).unwrap();
            assert_eq!(check(&f, &legacy, Some(name)), Match::KeepLegacyChecks);
            fs::create_dir(f.0.join(NS)).unwrap();
            assert_eq!(check(&f, &legacy, Some(name)), Match::Refuse);
        }
    }
    #[test]
    fn changed_namespace_file_or_payload_refused() {
        let f = Fixture::new();
        let (rec, _, exe) = f.good();
        let other_generation = [99; 16];
        fs::write(&rec, wire(Component::Peek, other_generation, digest(DATA))).unwrap();
        assert_eq!(check(&f, &current(), None), Match::Refuse);
        fs::write(&rec, wire(Component::Find, GEN, digest(DATA))).unwrap();
        assert_eq!(check(&f, &current(), None), Match::Refuse);
        fs::write(&rec, b"incomplete").unwrap();
        assert_eq!(check(&f, &current(), None), Match::Refuse);
        fs::write(&rec, wire(Component::Peek, GEN, digest(DATA))).unwrap();
        fs::write(&exe, b"other inert fixture bytes").unwrap();
        assert_eq!(check(&f, &current(), None), Match::Refuse);
    }
    #[test]
    fn all_reparse_nodes_refused_with_real_ntfs_metadata() {
        for at in ["root", "namespace", "active", "generation", "exe"] {
            let f = Fixture::new();
            let (rec, gendir, exe) = f.good();
            let other = Fixture::new();
            let (rec2, gen2, exe2) = other.good();
            if at == "root" {
                let base = Fixture::new();
                let alias = base.0.join("fixture-alias");
                symlink_dir(&f.0, &alias).unwrap();
                assert_eq!(
                    receipt::classify(Component::Peek, &current(), observe(&alias, f.id(), None)),
                    Match::Refuse
                );
                continue;
            }
            match at {
                "namespace" => {
                    fs::remove_dir_all(f.0.join(NS)).unwrap();
                    symlink_dir(other.0.join(NS), f.0.join(NS)).unwrap();
                }
                "active" => {
                    fs::remove_file(&rec).unwrap();
                    symlink_file(&rec2, &rec).unwrap();
                }
                "generation" => {
                    fs::remove_dir_all(&gendir).unwrap();
                    symlink_dir(&gen2, &gendir).unwrap();
                }
                "exe" => {
                    fs::remove_file(&exe).unwrap();
                    symlink_file(&exe2, &exe).unwrap();
                }
                _ => unreachable!(),
            }
            assert_eq!(check(&f, &current(), None), Match::Refuse, "{at}");
        }
    }
    #[test]
    fn multiply_linked_regular_files_refused() {
        for which in ["active", "exe"] {
            let f = Fixture::new();
            let (rec, _, exe) = f.good();
            let source = if which == "active" { rec } else { exe };
            fs::hard_link(source, f.0.join("fixture-link")).unwrap();
            assert_eq!(check(&f, &current(), None), Match::Refuse, "{which}");
        }
    }
}
