//! Components Hub may install. Installers always come from the current GitHub release.
use sha2::{Digest, Sha256};
use std::{
    fs::{File, OpenOptions},
    io,
    path::Path,
};

const IDS: [&str; 10] = [
    "native.clip",
    "native.disk",
    "native.find",
    "native.flow",
    "native.pack",
    "native.path",
    "native.peek",
    "native.run",
    "native.srez",
    "native.shell",
];

pub fn ids() -> Vec<String> {
    IDS.iter().map(|id| (*id).to_owned()).collect()
}

pub fn number(s: &str) -> Option<[u32; 3]> {
    if s.split('.').any(|p| {
        p.is_empty()
            || (p.len() > 1 && p.starts_with('0'))
            || !p.bytes().all(|b| b.is_ascii_digit())
    }) {
        return None;
    }
    let mut parts = s.split('.');
    let triplet = [
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
    ];
    parts.next().is_none().then_some(triplet)
}

pub fn check_file(path: &Path, size: u64, sha256: &str) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Hold the read handle until CreateProcess has opened the image.
        options.share_mode(1);
    }
    let mut input = options.open(path)?;
    if !input.metadata()?.is_file() || input.metadata()?.len() != size {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut hash = Sha256::new();
    io::copy(&mut input, &mut hash)?;
    if format!("{:x}", hash.finalize()) != sha256 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(input)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn known_packages_only() {
        for id in ids() {
            assert!(native_contracts::AppId::parse(&id).is_ok());
            assert_ne!(id, "native.hub");
        }
    }
    #[test]
    fn version_numbers_are_strict() {
        assert_eq!(number("0.1.14"), Some([0, 1, 14]));
        for bad in ["0.1.9-beta", "0.0.1.1", "unknown", "01.2.3", "1.2"] {
            assert!(number(bad).is_none());
        }
    }
    #[test]
    fn altered_installers_are_rejected() {
        let dir = std::env::temp_dir().join(format!("hub-hash-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("fixture");
        let sha = format!("{:x}", Sha256::digest(b"abc"));
        assert!(check_file(&path, 3, &sha).is_err());
        std::fs::write(&path, "abc").unwrap();
        assert!(check_file(&path, 3, &sha).is_ok());
        for corrupt in ["abd", "abcd"] {
            std::fs::write(&path, corrupt).unwrap();
            assert_eq!(
                check_file(&path, 3, &sha).unwrap_err().kind(),
                io::ErrorKind::InvalidData
            );
        }
        std::fs::remove_dir_all(dir).unwrap()
    }
}
