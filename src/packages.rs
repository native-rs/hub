//! Offline builds have a fixed, compile-time allowlist. The UI sends only a component id.
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{File, OpenOptions},
    io,
    path::{Path, PathBuf},
};

#[derive(Deserialize)]
struct Package {
    file: String,
    size: u64,
    sha256: String,
    version: String,
}

fn index() -> BTreeMap<String, Package> {
    serde_json::from_str(include_str!("../packages.json")).expect("invalid built-in package index")
}

pub fn ids() -> Vec<String> {
    index().into_keys().collect()
}

// Prefer the bundled installer when it is already as new as the public release.
#[cfg(windows)]
pub fn prefer_local(catalog: &native_contracts::runtime::Catalog, id: &str, offered: &str) -> bool {
    let Some(package) = index().remove(id) else { return false };
    let app = catalog.find(id);
    let version = app.as_ref().and_then(crate::versions::version);
    !newer(offered, &package.version)
        && eligible(id, &package, app.as_ref(), version.as_deref())
        && root().ok().and_then(|d| d.join(&package.file).metadata().ok())
            .is_some_and(|f| f.is_file() && f.len() == package.size)
}

fn root() -> io::Result<PathBuf> {
    Ok(std::env::current_exe()?
        .parent()
        .ok_or(io::ErrorKind::NotFound)?
        .join("packages"))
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
fn newer(candidate: &str, current: &str) -> bool {
    matches!((number(candidate),number(current)),(Some(a),Some(b)) if a>b)
}

fn verified(dir: &Path, p: &Package) -> io::Result<File> {
    check_file(&dir.join(&p.file), p.size, &p.sha256)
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

fn eligible(
    id: &str,
    p: &Package,
    installed: Option<&native_contracts::runtime::Installation>,
    version: Option<&str>,
) -> bool {
    let Some(app) = installed else { return true };
    // Never offer a Preview setup over an unrelated or stable installation.
    let folder = match id {
        "native.path" => "native Path Preview Local",
        "native.run" => "native/Run Preview",
        "native.pack" => "native/Pack Preview",
        "native.srez" => "native/Srez Preview",
        "native.clip" => "native/Clip Preview",
        "native.flow" => "native/Flow Preview",
        _ if native_contracts::runtime::component(id).is_none() => {
            let Some(key) = id.strip_prefix("native.") else {
                return false;
            };
            return app.id == id
                && app
                    .executable
                    .ends_with(format!("native/apps/{key}/{key}.exe"))
                && version.is_some_and(|v| newer(&p.version, v));
        }
        _ => return false,
    };
    let matched = app.id == id && app.executable.parent().is_some_and(|d| d.ends_with(folder));
    matched && version.is_some_and(|v| newer(&p.version, v))
}

#[cfg(windows)]
pub fn inventory(
    apps: &[native_contracts::runtime::Installation],
    versions: &BTreeMap<&String, String>,
) -> serde_json::Value {
    let dir = root().ok();
    let mut list = serde_json::Map::new();
    for (id, p) in index() {
        let app = apps.iter().find(|a| a.id == id);
        let available = dir.as_ref().is_some_and(|d| {
            d.join(&p.file)
                .metadata()
                .is_ok_and(|f| f.is_file() && f.len() == p.size)
        });
        let usable = available && eligible(&id, &p, app, versions.get(&id).map(String::as_str));
        list.insert(id,serde_json::json!({"version":p.version,"size":p.size,"available":available,"usable":usable}));
    }
    list.into()
}

#[cfg(windows)]
pub fn start(
    catalog: &native_contracts::runtime::Catalog,
    id: &str,
) -> io::Result<std::process::Child> {
    let p = index().remove(id).ok_or(io::ErrorKind::InvalidInput)?;
    let installed = catalog.find(id);
    let version = installed
        .as_ref()
        .and_then(crate::versions::version)
        .or_else(|| {
            catalog
                .snapshot()
                .manifests
                .into_iter()
                .find(|m| m.id.as_str() == id)
                .map(|m| m.version)
        });
    if !eligible(id, &p, installed.as_ref(), version.as_deref()) {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    let dir = root()?;
    let _guard = verified(&dir, &p)?;
    std::process::Command::new(dir.join(p.file))
        .current_dir(dir)
        .spawn()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn known_packages_only() {
        let all = index();
        assert_eq!(all.len(), 9);
        for (id, p) in all {
            assert!(native_contracts::AppId::parse(&id).is_ok());
            assert_ne!(id, "native.hub");
            assert_eq!(Path::new(&p.file).file_name().unwrap(), p.file.as_str());
            assert!(p.file.ends_with(".exe") && p.file.contains(&p.version));
            assert_eq!(p.sha256.len(), 64);
            assert!(p.sha256.bytes().all(|b| b.is_ascii_hexdigit()));
            assert!(p.size > 0);
        }
        assert!(root().unwrap().ends_with("packages"));
    }
    #[test]
    fn no_downgrades_or_unknown_versions() {
        assert!(newer("0.1.14", "0.1.9"));
        for old in ["0.1.14", "0.2.0", "0.1.9-beta", "0.0.1.1", "unknown"] {
            assert!(!newer("0.1.14", old))
        }
    }
    #[test]
    fn updates_respect_preview_channel() {
        use native_contracts::runtime::Installation;
        let pack = index();
        let id = "native.flow";
        let p = &pack[id];
        let mut app = Installation {
            id: id.into(),
            name: "Flow".into(),
            executable: PathBuf::from("Programs/native/Flow/Flow.exe"),
            enabled: true,
            actions: vec![],
        };
        assert!(eligible(id, p, None, None));
        assert!(!eligible(id, p, Some(&app), Some("0.2.0")));
        app.executable = PathBuf::from("Programs/native/Flow Preview/Flow.exe");
        assert!(eligible(id, p, Some(&app), Some("0.2.0")));
        assert!(!eligible(id, p, Some(&app), None));
        assert!(!eligible(id, p, Some(&app), Some(&p.version)));
    }
    #[test]
    fn preview_only_upgrades_the_same_component_and_channel() {
        for (id, p) in index() {
            let Some(client) = native_contracts::runtime::component(&id) else {
                let key = &id[7..];
                let app = native_contracts::runtime::Installation {
                    id: id.clone(),
                    name: key.into(),
                    executable: PathBuf::from(format!("Programs/native/apps/{key}/{key}.exe")),
                    enabled: true,
                    actions: vec![],
                };
                assert!(eligible(&id, &p, Some(&app), Some("0.0.1")));
                assert!(!eligible(&id, &p, Some(&app), Some(&p.version)));
                continue;
            };
            let mut app = native_contracts::runtime::Installation {
                id: id.clone(),
                name: client.name.into(),
                enabled: true,
                actions: vec![],
                executable: PathBuf::from("Programs/native")
                    .join(client.name)
                    .join(client.exe),
            };
            assert!(!eligible(&id, &p, Some(&app), Some("0.0.1")));
            let dir = if id == "native.path" {
                "native Path Preview Local".into()
            } else {
                format!("native/{} Preview", p.file.split('-').next().unwrap())
            };
            app.executable = PathBuf::from("Programs").join(dir).join(client.exe);
            assert!(eligible(&id, &p, Some(&app), Some("0.0.1")), "{id}");
            assert!(!eligible(&id, &p, Some(&app), Some(&p.version)));
            assert!(!eligible(&id, &p, Some(&app), Some("99.0.0")));
            assert!(!eligible(&id, &p, Some(&app), None));
        }
    }
    #[test]
    fn altered_installers_are_rejected() {
        let dir = std::env::temp_dir().join(format!("hub-hash-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let p = Package {
            file: "fixture".into(),
            size: 3,
            sha256: format!("{:x}", Sha256::digest(b"abc")),
            version: "0.1.0".into(),
        };
        let path = dir.join(&p.file);
        assert!(verified(&dir, &p).is_err());
        std::fs::write(&path, "abc").unwrap();
        assert!(verified(&dir, &p).is_ok());
        for corrupt in ["abd", "abcd"] {
            std::fs::write(&path, corrupt).unwrap();
            assert_eq!(
                verified(&dir, &p).unwrap_err().kind(),
                io::ErrorKind::InvalidData
            );
        }
        std::fs::remove_dir_all(dir).unwrap()
    }
    #[test]
    #[ignore = "requires the local installer bundle"]
    fn verify_bundle() {
        for p in index().values() {
            verified(Path::new("dist/packages"), p).unwrap();
        }
    }
}
