//! Test-only implementation of the proposed official catalog schema. No network or execution.
use serde::Deserialize;
use std::collections::BTreeSet;

const ORG_ID: u64 = 367345899;
const HUB_REPO_ID: u64 = 1491168796;
const MAX_BYTES: usize = 64 * 1024;

#[derive(Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Catalog {
    schema: u16,
    generation: u64,
    components: Vec<Card>,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Card {
    id: String,
    name: String,
    summary: String,
    icon: Icon,
    repo: String,
    repo_id: u64,
    policy: Policy,
}
#[derive(Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Icon {
    Document,
    Folder,
    Search,
    Archive,
    Desktop,
    Settings,
}
#[derive(Debug, PartialEq, Eq, Deserialize)]
enum Policy {
    #[serde(rename = "sdk-x64-v1")]
    SdkX64V1,
}

/// Metadata obtained separately from GitHub by a future bounded client, never from a card.
struct GitHubRepo<'a> {
    id: u64,
    owner_id: u64,
    full_name: &'a str,
    public_active: bool,
}
impl GitHubRepo<'_> {
    fn is(&self, id: u64, slug: &str) -> bool {
        self.public_active
            && self.owner_id == ORG_ID
            && self.id == id
            && self.full_name.strip_prefix("native-rs/") == Some(slug)
    }
}
fn label(s: &str, max: usize) -> bool {
    !s.is_empty() && s.trim()==s && s.chars().count()<=max && !s.chars().any(|c|c.is_control() || matches!(c,'\u{061c}'|'\u{200b}'..='\u{200f}'|'\u{2028}'..='\u{202e}'|'\u{2060}'..='\u{206f}'|'\u{feff}'))
}
fn slug(s: &str) -> bool {
    let b = s.as_bytes();
    (1..=47).contains(&b.len())
        && b[0].is_ascii_lowercase()
        && b.iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
        && !s.ends_with('-')
        && !s.contains("--")
        && !matches!(
            s,
            "hub"
                | "sdk"
                | "bridge"
                | "design"
                | "host"
                | "core"
                | "con"
                | "prn"
                | "aux"
                | "nul"
                | "shift"
                | "ctrl"
        )
        && !(b.len() == 4
            && (s.starts_with("lpt") || s.starts_with("com"))
            && b[3].is_ascii_digit())
}
fn parse(authority: &GitHubRepo<'_>, bytes: &[u8], cached: Option<&Catalog>) -> Option<Catalog> {
    if bytes.len() > MAX_BYTES || !authority.is(HUB_REPO_ID, "hub") {
        return None;
    }
    let c: Catalog = serde_json::from_slice(bytes).ok()?;
    if c.schema != 1 || c.generation == 0 || c.components.len() > 64 {
        return None;
    }
    // Reserve both installable products and planned built-in cards, even off-network.
    let builtin: Vec<serde_json::Value> =
        serde_json::from_slice(include_bytes!("../catalog.v1.json")).ok()?;
    let installed = crate::packages::ids();
    let mut ids = BTreeSet::new();
    let mut repos = BTreeSet::new();
    for p in &c.components {
        if !slug(&p.repo)
            || p.id.strip_prefix("native.") != Some(p.repo.as_str())
            || p.repo_id == 0
            || p.repo_id == HUB_REPO_ID
            || installed.contains(&p.id)
            || builtin
                .iter()
                .any(|product| product.get("id").and_then(|s| s.as_str()) == Some(p.id.as_str()))
            || !ids.insert(&p.id)
            || !repos.insert(p.repo_id)
            || !label(&p.name, 32)
            || !label(&p.summary, 72)
        {
            return None;
        }
    }
    if cached
        .is_some_and(|p| c.generation < p.generation || c.generation == p.generation && *p != c)
    {
        return None;
    }
    Some(c)
}
struct Asset<'a> {
    id: u64,
    name: &'a str,
    bytes: u64,
    server_digest: Option<&'a str>,
}
struct Release<'a> {
    tag: &'a str,
    draft: bool,
    prerelease: bool,
    published: bool,
    assets: &'a [Asset<'a>],
}
/// Discovery only. No path, URL, command, or execution authority escapes this check.
#[derive(Debug, PartialEq, Eq)]
struct Candidate<'a> {
    version: [u32; 3],
    asset_id: u64,
    bytes: u64,
    sha256: &'a str,
}
fn select<'a>(c: &Card, source: &GitHubRepo<'_>, r: &Release<'a>) -> Option<Candidate<'a>> {
    if !source.is(c.repo_id, &c.repo) || r.draft || r.prerelease || !r.published {
        return None;
    }
    let tag = r.tag.strip_prefix('v')?;
    let v = crate::packages::number(tag)?;
    let name = format!("{}-Setup-{tag}-x64.exe", c.repo);
    let mut it = r
        .assets
        .iter()
        .filter(|a| a.name.eq_ignore_ascii_case(&name));
    let a = it.next()?;
    if a.name != name
        || it.next().is_some()
        || a.id == 0
        || !(1..=512 * 1024 * 1024).contains(&a.bytes)
    {
        return None;
    }
    let digest = a.server_digest?.strip_prefix("sha256:")?;
    if digest.len() != 64
        || !digest
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return None;
    }
    Some(Candidate {
        version: v,
        asset_id: a.id,
        bytes: a.bytes,
        sha256: digest,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    fn hub() -> GitHubRepo<'static> {
        GitHubRepo {
            id: HUB_REPO_ID,
            owner_id: ORG_ID,
            full_name: "native-rs/hub",
            public_active: true,
        }
    }
    fn candidate() -> Value {
        json!({"schema":1,"generation":2,"components":[{"id":"native.demo","name":"Демо","summary":"Просмотреть документ","icon":"document","repo":"demo","repo_id":1001,"policy":"sdk-x64-v1"}]})
    }
    fn get(v: &Value, c: Option<&Catalog>) -> Option<Catalog> {
        parse(&hub(), &serde_json::to_vec(v).unwrap(), c)
    }
    #[test]
    fn authority_size_identity_and_cache_fail_closed() {
        let first = parse(
            &hub(),
            include_bytes!("../review/official-catalog/seed.v1.json"),
            None,
        )
        .unwrap();
        let good = candidate();
        let second = get(&good, Some(&first)).unwrap();
        assert!(get(&good, Some(&second)).is_some());
        let mut same = good.clone();
        same["components"][0]["name"] = json!("Другое");
        assert!(get(&same, Some(&second)).is_none());
        assert!(
            parse(
                &hub(),
                include_bytes!("../review/official-catalog/seed.v1.json"),
                Some(&second)
            )
            .is_none()
        );
        assert!(
            parse(
                &GitHubRepo {
                    owner_id: 123,
                    ..hub()
                },
                &serde_json::to_vec(&good).unwrap(),
                None
            )
            .is_none()
        );
        assert!(
            parse(
                &GitHubRepo { id: 123, ..hub() },
                &serde_json::to_vec(&good).unwrap(),
                None
            )
            .is_none()
        );
        assert!(parse(&hub(), &vec![b' '; MAX_BYTES + 1], None).is_none());
        assert!(
            parse(
                &hub(),
                br#"{"schema":1,"schema":1,"generation":1,"components":[]}"#,
                None
            )
            .is_none()
        );
        for (k, v) in [
            ("repo", json!("../notes")),
            ("id", json!("native.other")),
            ("repo_id", json!(0)),
            ("policy", json!("script")),
            ("icon", json!("<svg>")),
            ("summary", json!("Счёт\u{202e}")),
            ("url", json!("https://example.test/a")),
            ("args", json!("/run")),
            ("capabilities", json!(["file.preview"])),
        ] {
            let mut bad = good.clone();
            bad["components"][0][k] = v;
            assert!(get(&bad, None).is_none(), "{k}");
        }
        for name in [
            "path", "hub", "shell", "term", "note", "task", "com1", "sdk",
        ] {
            let mut b = good.clone();
            b["components"][0]["id"] = json!(format!("native.{name}"));
            b["components"][0]["repo"] = json!(name);
            assert!(get(&b, None).is_none())
        }
        let mut d = good.clone();
        d["components"]
            .as_array_mut()
            .unwrap()
            .push(good["components"][0].clone());
        assert!(get(&d, None).is_none());
    }
    #[test]
    fn correct_active_github_repo_and_unique_exact_public_asset_only() {
        let good = get(&candidate(), None).unwrap();
        let card = &good.components[0];
        let repo = GitHubRepo {
            id: 1001,
            owner_id: ORG_ID,
            full_name: "native-rs/demo",
            public_active: true,
        };
        let base = "demo-Setup-0.1.1-x64.exe";
        let dg = format!("sha256:{}", "9a".repeat(32));
        let assets = [Asset {
            id: 678,
            name: base,
            bytes: 12345,
            server_digest: Some(&dg),
        }];
        let r = Release {
            tag: "v0.1.1",
            draft: false,
            prerelease: false,
            published: true,
            assets: &assets,
        };
        assert_eq!(select(card, &repo, &r).unwrap().asset_id, 678);
        for bad in [
            GitHubRepo { id: 1002, ..repo },
            GitHubRepo {
                owner_id: 100,
                ..repo
            },
            GitHubRepo {
                full_name: "other/demo",
                ..repo
            },
            GitHubRepo {
                public_active: false,
                ..repo
            },
        ] {
            assert!(select(card, &bad, &r).is_none())
        }
        for bad in [
            Release { draft: true, ..r },
            Release {
                prerelease: true,
                ..r
            },
            Release {
                published: false,
                ..r
            },
            Release {
                tag: "v0.1.1-rc.1",
                ..r
            },
            Release {
                tag: "v00.1.1",
                ..r
            },
        ] {
            assert!(select(card, &repo, &bad).is_none())
        }
        for bad in [
            Asset {
                name: "other.exe",
                ..assets[0]
            },
            Asset {
                name: "DEMO-Setup-0.1.1-x64.exe",
                ..assets[0]
            },
            Asset {
                server_digest: None,
                ..assets[0]
            },
            Asset {
                server_digest: Some("sha256:bad"),
                ..assets[0]
            },
            Asset {
                bytes: 0,
                ..assets[0]
            },
            Asset { id: 0, ..assets[0] },
        ] {
            assert!(
                select(
                    card,
                    &repo,
                    &Release {
                        assets: &[bad],
                        ..r
                    }
                )
                .is_none()
            )
        }
        let twice = [Asset { ..assets[0] }, Asset { ..assets[0] }];
        assert!(
            select(
                card,
                &repo,
                &Release {
                    assets: &twice,
                    ..r
                }
            )
            .is_none()
        );
    }
}
