use super::*;
use serde_json::{Value, json};

fn pick(target: &Target, rows: Vec<Value>) -> Result<Option<Offer>> {
    select(target, serde_json::to_vec(&rows).unwrap().as_slice())
}

/// Local release-candidate rehearsal, deliberately not a public feed test:
/// the package bytes/receipts come from a single exact official Windows artifact.
/// No installation, user registry access, network calls or application fallback.
#[test]
#[ignore = "requires exact Windows companion candidate and independently reviewed hashes"]
fn check_held_light_companions_before_publication() {
    let dir =
        std::path::PathBuf::from(std::env::var_os("HUB_HELD_LIGHT_DIR").expect("candidate dir"));
    let receipts: Value =
        serde_json::from_slice(&std::fs::read(dir.join("reviewed.json")).unwrap()).unwrap();
    let semver = "0.1.3";
    assert_eq!(receipts["tag"], "light-v0.3.8");
    let current: Vec<Value> =
        serde_json::from_slice(&std::fs::read(dir.join("published-path.json")).unwrap()).unwrap();
    assert!(
        !current.iter().any(|r| r["tag_name"] == receipts["tag"]),
        "expected a pre-publication snapshot"
    );
    let rows = receipts["packages"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    let mut assets = Vec::new();
    for (i, title) in ["Peek", "Find", "Disk"].into_iter().enumerate() {
        let filename = format!("{title}-Preview-Setup-{semver}-x64.exe");
        let exact = rows
            .iter()
            .filter(|r| r["name"] == filename)
            .collect::<Vec<_>>();
        assert_eq!(exact.len(), 1);
        let row = exact[0];
        let digest = row["sha256"].as_str().unwrap();
        let size = row["bytes"].as_u64().unwrap();
        assert!(size > 0 && size <= MAX_SIZE && digest.len() == 64);
        let actual_file = dir.join(&filename);
        assert_eq!(std::fs::metadata(&actual_file).unwrap().len(), size);
        let sum = std::fs::read_to_string(dir.join(format!("{filename}.sha256"))).unwrap();
        let words: Vec<_> = sum.split_whitespace().collect();
        assert_eq!(words.len(), 2);
        assert_eq!(words[0], digest);
        assert_eq!(words[1].trim_start_matches('*'), filename);
        // Placeholders for an unpublished release; these are not GitHub asset IDs.
        assets.push(json!({"name": filename, "id": i + 1, "state":"uploaded",
                          "size": size, "digest": format!("sha256:{digest}")}));
    }
    let held =
        json!({"tag_name":receipts["tag"], "draft":false,"prerelease":false,"assets":assets});
    let full = Target {
        id: "native.path".into(),
        version: "0.0.0".into(),
        channel: Channel::Rebuilt,
    };
    let published_full = pick(&full, current.clone())
        .unwrap()
        .expect("public full Path");
    for first in [true, false] {
        let mut list = current.clone();
        if first {
            list.insert(0, held.clone())
        } else {
            list.push(held.clone())
        }
        let unchanged = pick(&full, list.clone()).unwrap().unwrap();
        assert_eq!(
            (unchanged.name, unchanged.asset, unchanged.sha256),
            (
                published_full.name.clone(),
                published_full.asset,
                published_full.sha256.clone()
            ),
            "full Path changed"
        );
        for title in ["Peek", "Find", "Disk"] {
            let name = format!("{title}-Preview-Setup-{semver}-x64.exe");
            let target = Target {
                id: format!("native.{}", title.to_ascii_lowercase()),
                version: "0.0.0".into(),
                channel: Channel::Preview,
            };
            for old in ["0.0.0", "0.1.1", "0.1.2"] {
                let t = Target {
                    version: old.into(),
                    ..target.clone()
                };
                let offer = pick(&t, list.clone())
                    .unwrap()
                    .expect("candidate not offered");
                assert_eq!(
                    (
                        offer.name.as_str(),
                        offer.version.as_str(),
                        offer.fresh,
                        offer.migration
                    ),
                    (name.as_str(), semver, old == "0.0.0", false)
                );
                let output = tempfile::tempdir().unwrap();
                let ready = stage(
                    &offer,
                    std::fs::File::open(dir.join(&name)).unwrap(),
                    output.path(),
                    &AtomicBool::new(false),
                    |_| {},
                )
                .unwrap();
                assert_eq!(
                    std::fs::metadata(ready.dir.path().join(&name))
                        .unwrap()
                        .len(),
                    offer.size
                );
            }
            assert!(
                pick(
                    &Target {
                        version: semver.into(),
                        ..target
                    },
                    list.clone()
                )
                .unwrap()
                .is_none()
            );
        }
    }
    println!(
        "Held installers checked: 3 exact descriptions, 18 actual staged files; no public Hub update is claimed"
    );
}

/// A second independent Path release from the same GitHub repository must
/// never replace a light companion, even when the new full release sorts first.
#[test]
#[ignore = "requires an exact Windows full Path candidate and independent release receipt"]
fn check_held_full_path_before_publication() {
    let dir =
        std::path::PathBuf::from(std::env::var_os("HUB_HELD_PATH_DIR").expect("candidate dir"));
    let receipt: Value =
        serde_json::from_slice(&std::fs::read(dir.join("reviewed.json")).unwrap()).unwrap();
    let file = "Path-Rebuilt-Preview-Setup-0.3.78.exe";
    assert_eq!(receipt["tag"], "v0.3.78");
    assert_eq!(receipt["name"], file);
    let digest = receipt["sha256"].as_str().unwrap();
    let n = receipt["bytes"].as_u64().unwrap();
    assert!(n > 0 && n <= MAX_SIZE && digest.len() == 64);
    assert_eq!(std::fs::metadata(dir.join(file)).unwrap().len(), n);
    let side = std::fs::read_to_string(dir.join(format!("{file}.sha256"))).unwrap();
    let words = side.split_whitespace().collect::<Vec<_>>();
    assert_eq!(words.len(), 2);
    assert_eq!(words[0], digest);
    assert_eq!(words[1].trim_start_matches('*'), file);
    let published: Vec<Value> =
        serde_json::from_slice(&std::fs::read(dir.join("published-path.json")).unwrap()).unwrap();
    assert!(!published.iter().any(|r| r["tag_name"] == receipt["tag"]));
    let held = json!({"tag_name":receipt["tag"],"draft":false,"prerelease":false,"assets":[{"name":file,"id":1,"state":"uploaded","size":n,"digest":format!("sha256:{digest}")}]});
    for first in [true, false] {
        let mut feed = published.clone();
        if first {
            feed.insert(0, held.clone());
        } else {
            feed.push(held.clone());
        }
        for title in ["peek", "find", "disk"] {
            let t = Target {
                id: format!("native.{title}"),
                version: "0.0.0".into(),
                channel: Channel::Preview,
            };
            let before = pick(&t, published.clone()).unwrap().unwrap();
            let after = pick(&t, feed.clone()).unwrap().unwrap();
            assert_eq!(
                (after.name, after.asset, after.sha256),
                (before.name, before.asset, before.sha256)
            );
        }
        let target = Target {
            id: "native.path".into(),
            version: "0.3.78".into(),
            channel: Channel::Rebuilt,
        };
        for (v, chan, migrate) in [
            ("0.0.0", Channel::Rebuilt, false),
            ("0.3.1", Channel::Legacy, true),
            ("0.3.71", Channel::Rebuilt, false),
            ("0.3.75", Channel::Rebuilt, false),
            ("0.3.76", Channel::Rebuilt, false),
            ("0.3.77", Channel::Rebuilt, false),
        ] {
            let installed = Target {
                version: v.into(),
                channel: chan,
                ..target.clone()
            };
            let offer = pick(&installed, feed.clone()).unwrap().unwrap();
            assert_eq!(
                (
                    offer.name.as_str(),
                    offer.version.as_str(),
                    offer.size,
                    offer.sha256.as_str(),
                    offer.fresh,
                    offer.migration
                ),
                (file, "0.3.78", n, digest, v == "0.0.0", migrate)
            );
            let out = tempfile::tempdir().unwrap();
            let staged = stage(
                &offer,
                std::fs::File::open(dir.join(file)).unwrap(),
                out.path(),
                &AtomicBool::new(false),
                |_| {},
            )
            .unwrap();
            assert_eq!(
                std::fs::metadata(staged.dir.path().join(file))
                    .unwrap()
                    .len(),
                n
            );
        }
        assert!(pick(&target, feed).unwrap().is_none());
    }
    println!(
        "Pre-publication full Path: 12 exact stages, both release orders; all three companion choices unchanged. Not a public install."
    );
}
