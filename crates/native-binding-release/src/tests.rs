use super::*;
use serde_json::{Value, json};
use sigstore_types::Sha256Hash;

const EXAMPLE: &[u8] = include_bytes!("../tests/fixtures/manifest-structural-only.json");
const REAL_GH: &str = include_str!("../tests/fixtures/gh-cli-attestation-3120304.sigstore.json");
const REAL_SHA: &str = "fdb77f31b8a6dd23c3fd858758d692a45f7fc76383e37d475bdcae038df92afc";
const REAL_FILE: &str = "gh_2.62.0_macOS_arm64.zip";
const REAL_SAN: &str =
    "https://github.com/cli/cli/.github/workflows/deployment.yml@refs/heads/trunk";

fn example() -> Manifest {
    decode_manifest(EXAMPLE, Component::Clip, "0.9.9").unwrap()
}
fn asset(p: &Proof, id: u64, name: &str, digest: &str, size: u64) -> Value {
    json!({
        "id": id, "name": name, "state": "uploaded", "size": size,
        "digest": format!("sha256:{digest}"),
        "browser_download_url": format!("https://github.com/{}/releases/download/{}/{name}", p.repo, p.tag)
    })
}
fn public() -> [Value; 3] {
    let m = example();
    let p = &m.proof;
    [
        json!({"id": p.repo_id, "full_name": p.repo, "private": false,
            "owner":{"id": OWNER_ID,"login": OWNER}}),
        json!({"id": p.release_id, "tag_name": p.tag, "target_commitish": p.commit,
        "draft": false, "prerelease": false, "published_at": "2026-12-22T00:00:00Z",
        "assets":[
            asset(p,p.asset_id,&p.asset,&p.asset_sha256,p.asset_bytes),
            asset(p,p.asset_id+10,MANIFEST,&sha256(EXAMPLE),EXAMPLE.len() as u64),
            asset(p,p.asset_id+11,BUNDLE,&sha256(b"synthetic bundle bytes"),b"synthetic bundle bytes".len() as u64)
        ]}),
        json!({"sha":p.commit}),
    ]
}
fn check(pubdata: &[Value; 3]) -> Result<(), Rejection> {
    let [a, b, c] = pubdata.clone().map(|x| serde_json::to_vec(&x).unwrap());
    check_public(
        PublicMetadata {
            repository: &a,
            release: &b,
            tag_commit: &c,
        },
        &example().proof,
        EXAMPLE,
        b"synthetic bundle bytes",
    )
}

#[test]
fn signed_release_path_is_disabled_until_real_signer_provisioned() {
    // Even ideal-looking synthetic metadata and a historical exact PE proof
    // cannot add a runtime owner without the pinned real signer.
    let [a, b, c] = public().map(|x| serde_json::to_vec(&x).unwrap());
    let r = verify_release(
        Component::Clip,
        "0.9.9",
        PublicMetadata {
            repository: &a,
            release: &b,
            tag_commit: &c,
        },
        EXAMPLE,
        REAL_GH.as_bytes(),
    );
    assert_eq!(r.err(), Some(Rejection::NotProvisioned));
}

#[test]
fn version_canonical_and_component_identity_exact() {
    assert!(example().proof.exe_sha256.len() == 64);
    assert!(decode_manifest(EXAMPLE, Component::Srez, "0.9.9").is_err());
    for v in [
        "0.9.8",
        "0.9.10",
        "v0.9.9",
        "00.9.9",
        "0.9.9-preview",
        "0.9.9+build",
        "../0.9.9",
        "0.9.9/evil",
        "1.2.99999999999",
    ] {
        assert!(decode_manifest(EXAMPLE, Component::Clip, v).is_err(), "{v}");
    }
    for (field, bad) in [
        ("repo", json!("foreign/clip")),
        ("repo_id", json!(1491166841)),
        ("component", json!("native.other")),
        ("protocol", json!("windows.clipboard.sync.v2")),
        ("family", json!("inno")),
        ("arp", json!("Buffer.Clipboard_is1")),
        ("exe", json!("evil.exe")),
        ("publisher", json!("native")),
        ("tag", json!("v0.9.99")),
        ("asset", json!("../../Buffer.exe")),
        ("attestation_run", json!(0)),
        ("attestation_attempt", json!(0)),
        ("prerelease", json!(true)),
        ("exe_bytes", json!(0)),
        ("exe_sha256", json!("0")),
    ] {
        let mut m: Value = serde_json::from_slice(EXAMPLE).unwrap();
        m["proof"][field] = bad;
        assert!(
            decode_manifest(&serde_json::to_vec(&m).unwrap(), Component::Clip, "0.9.9").is_err(),
            "{field}"
        );
    }
}
#[test]
fn duplicate_field_unknown_field_and_size_fail() {
    let mut m: Value = serde_json::from_slice(EXAMPLE).unwrap();
    m["extra"] = json!("not allowed");
    assert!(decode_manifest(&serde_json::to_vec(&m).unwrap(), Component::Clip, "0.9.9").is_err());
    let m = String::from_utf8(EXAMPLE.to_vec()).unwrap().replace(
        r#""schema":"#,
        r#""schema":"native.binding-release.v1","schema":"#,
    );
    assert!(decode_manifest(m.as_bytes(), Component::Clip, "0.9.9").is_err());
    assert_eq!(
        decode_manifest(&vec![0; MAX_MANIFEST + 1], Component::Clip, "0.9.9").err(),
        Some(Rejection::TooLarge)
    );
}

#[test]
fn public_release_is_exact_and_stable_not_merely_latest() {
    assert_eq!(check(&public()), Ok(()));
    let variants: [(usize, &str, Value); 12] = [
        (0, "id", json!(1)),
        (0, "full_name", json!("native-rs/foreign")),
        (0, "private", json!(true)),
        (1, "id", json!(1)),
        (1, "draft", json!(true)),
        (1, "prerelease", json!(true)),
        (1, "tag_name", json!("v0.9.10")),
        (1, "target_commitish", json!("main")),
        (1, "published_at", Value::Null),
        (2, "sha", json!("0000000000000000000000000000000000000000")),
        (0, "owner", json!({"id":1,"login":OWNER})),
        (1, "assets", json!([])),
    ];
    for (i, key, new) in variants {
        let mut b = public();
        b[i][key] = new;
        assert!(check(&b).is_err(), "{i}/{key}");
    }
}
#[test]
fn payload_head_identity_and_unique_asset_checked() {
    for (i, k, v) in [
        (0, "id", json!(123)),
        (0, "digest", json!("sha256:0123")),
        (0, "size", json!(7)),
        (0, "state", json!("new")),
        (
            0,
            "browser_download_url",
            json!("https://unrelated.invalid/a"),
        ),
        (1, "digest", json!("sha256:0123")),
        (2, "size", json!(0)),
        (2, "name", json!("unknown.json")),
    ] {
        let mut b = public();
        b[1]["assets"][i][k] = v;
        assert!(check(&b).is_err(), "{i}/{k}");
    }
    let mut b = public();
    let same = b[1]["assets"][0].clone();
    b[1]["assets"].as_array_mut().unwrap().push(same);
    assert!(check(&b).is_err());
    let mut b = public();
    b[1]["assets"][2]["id"] = b[1]["assets"][1]["id"].clone();
    assert!(check(&b).is_err());
}
fn official_verifier() -> Verifier {
    Verifier::new(&TrustedRoot::from_json(SIGSTORE_PRODUCTION_TRUSTED_ROOT).unwrap()).unwrap()
}
fn official_bundle() -> Bundle {
    Bundle::from_json(REAL_GH).unwrap()
}

#[test]
fn genuine_github_public_attestation_offline_is_cryptographically_verified() {
    // No network, no own signing key, and no verification relaxations.
    // The pinned GitHub CLI sample is not a trusted native component.
    let b = official_bundle();
    require_statement(&b, REAL_FILE, REAL_SHA).unwrap();
    let v = official_verifier();
    let p = VerificationPolicy::new(IdentityMatcher::Uri(REAL_SAN.into()), ISSUER);
    let digest = Sha256Hash::from_hex(REAL_SHA).unwrap();
    let r = v.verify(digest, &b, &p).unwrap();
    assert!(
        r.certificate_verified()
            && r.sct_verified()
            && r.tlog_verified()
            && r.identity_policy_checked()
    );
    assert!(!r.verified_timestamps().is_empty());
    assert_eq!(
        r.certificate()
            .unwrap()
            .ci_claims
            .source_repository_identifier
            .as_deref(),
        Some("212613049")
    );
    assert_eq!(
        r.certificate()
            .unwrap()
            .ci_claims
            .source_repository_owner_identifier
            .as_deref(),
        Some("59704711")
    );
    assert_eq!(
        check_signer(
            &r,
            SignerPin {
                san: REAL_SAN,
                digest: "cd3f2ad064fbeca17d330e321fef0591eaa0fea5"
            },
            Component::Clip,
            &example().proof
        ),
        Err(Rejection::WrongSigner)
    );
    assert!(require_statement(&b, MANIFEST, REAL_SHA).is_err());
}
#[test]
fn crypto_rejects_modified_artifact_wrong_signer_and_wrong_issuer() {
    let b = official_bundle();
    let v = official_verifier();
    let digest = Sha256Hash::from_hex(REAL_SHA).unwrap();
    let good = VerificationPolicy::new(IdentityMatcher::Uri(REAL_SAN.into()), ISSUER);
    let other = VerificationPolicy::new(
        IdentityMatcher::Uri("https://github.com/other/other".into()),
        ISSUER,
    );
    let wrong_issuer = VerificationPolicy::new(
        IdentityMatcher::Uri(REAL_SAN.into()),
        "https://other.invalid",
    );
    assert!(v.verify(b"not the artifact", &b, &good).is_err());
    assert!(v.verify(digest, &b, &other).is_err());
    assert!(v.verify(digest, &b, &wrong_issuer).is_err());
    assert!(
        require_crypto(
            EXAMPLE,
            &b,
            SignerPin {
                san: REAL_SAN,
                digest: "cd3f2ad064fbeca17d330e321fef0591eaa0fea5"
            }
        )
        .is_err()
    );
}
#[test]
fn crypto_rejects_missing_rekor_timestamp_and_tampered_signature() {
    let v = official_verifier();
    let digest = Sha256Hash::from_hex(REAL_SHA).unwrap();
    let p = VerificationPolicy::new(IdentityMatcher::Uri(REAL_SAN.into()), ISSUER);
    let mut b: Value = serde_json::from_str(REAL_GH).unwrap();
    b["verificationMaterial"]["tlogEntries"] = json!([]);
    // Strict verifier must not accept even if certificate was valid and
    // artifact signature itself is real.
    if let Ok(b) = Bundle::from_json(&b.to_string()) {
        assert!(v.verify(digest, &b, &p).is_err());
    }
    let mut b: Value = serde_json::from_str(REAL_GH).unwrap();
    b["verificationMaterial"]["tlogEntries"][0]["inclusionProof"]["checkpoint"]["envelope"] =
        json!("tampered");
    if let Ok(b) = Bundle::from_json(&b.to_string()) {
        assert!(v.verify(digest, &b, &p).is_err());
    }
    let mut b: Value = serde_json::from_str(REAL_GH).unwrap();
    let s = b["dsseEnvelope"]["signatures"][0]["sig"].as_str().unwrap();
    let mut s = s.as_bytes().to_vec();
    s[0] = if s[0] == b'A' { b'B' } else { b'A' };
    b["dsseEnvelope"]["signatures"][0]["sig"] = json!(String::from_utf8(s).unwrap());
    if let Ok(b) = Bundle::from_json(&b.to_string()) {
        assert!(v.verify(digest, &b, &p).is_err());
    }
}

#[test]
fn each_certificate_claim_is_independently_bound_to_the_native_publisher() {
    // Structural policy fixture ONLY: this object cannot construct a
    // VerificationResult or VerifiedRelease and is never read by production.
    let m = example();
    let p = &m.proof;
    let signer = SignerPin {
        san: "https://github.com/native-rs/sdk/.github/workflows/test-fixture.yml@deadbeef",
        digest: "0123456789abcdef0123456789abcdef01234567",
    };
    let mut ci = sigstore_crypto::FulcioCiClaims::default();
    ci.build_signer_uri = Some(signer.san.into());
    ci.build_signer_digest = Some(signer.digest.into());
    ci.runner_environment = Some("github-hosted".into());
    ci.source_repository_uri = Some(format!("https://github.com/{}", p.repo));
    ci.source_repository_identifier = Some(p.repo_id.to_string());
    ci.source_repository_owner_uri = Some("https://github.com/native-rs".into());
    ci.source_repository_owner_identifier = Some(OWNER_ID.to_string());
    ci.source_repository_ref = Some("refs/heads/main".into());
    ci.source_repository_digest = Some(p.commit.clone());
    ci.source_repository_visibility_at_signing = Some("public".into());
    ci.build_trigger = Some("push".into());
    ci.build_config_uri = Some(
        "https://github.com/native-rs/clip/.github/workflows/windows.yml@refs/heads/main".into(),
    );
    ci.build_config_digest = Some(p.commit.clone());
    ci.run_invocation_uri = Some(format!(
        "https://github.com/native-rs/clip/actions/runs/{}/attempts/{}",
        p.attestation_run, p.attestation_attempt
    ));
    assert_eq!(check_claims(&ci, signer, Component::Clip, p), Ok(()));
    macro_rules! deny {
        ($field:ident, $bad:expr) => {{
            let mut other = ci.clone();
            other.$field = Some($bad.into());
            assert_eq!(
                check_claims(&other, signer, Component::Clip, p),
                Err(Rejection::WrongSigner),
                stringify!($field)
            );
            other.$field = None;
            assert_eq!(
                check_claims(&other, signer, Component::Clip, p),
                Err(Rejection::WrongSigner),
                stringify!($field)
            );
        }};
    }
    deny!(
        build_signer_uri,
        "https://github.com/native-rs/sdk/.github/workflows/other.yml"
    );
    deny!(
        build_signer_digest,
        "ffffffffffffffffffffffffffffffffffffffff"
    );
    deny!(runner_environment, "self-hosted");
    deny!(source_repository_uri, "https://github.com/native-rs/other");
    deny!(source_repository_identifier, "1");
    deny!(source_repository_owner_uri, "https://github.com/other");
    deny!(source_repository_owner_identifier, "1");
    deny!(source_repository_ref, "refs/pull/42/merge");
    deny!(
        source_repository_digest,
        "ffffffffffffffffffffffffffffffffffffffff"
    );
    deny!(source_repository_visibility_at_signing, "private");
    deny!(build_trigger, "pull_request_target");
    deny!(
        build_config_uri,
        "https://github.com/native-rs/clip/.github/workflows/other.yml"
    );
    deny!(
        build_config_digest,
        "ffffffffffffffffffffffffffffffffffffffff"
    );
    deny!(
        run_invocation_uri,
        format!(
            "https://github.com/native-rs/clip/actions/runs/{}/attempts/{}",
            p.attestation_run,
            p.attestation_attempt + 1
        )
    );
}

#[test]
#[ignore = "requires the exact official public GitHub CLI release fixture bytes; no network during verification"]
fn genuine_github_public_artifact_bytes_offline() {
    let path =
        std::env::var_os("NATIVE_BINDING_TEST_REAL_ARTIFACT").expect("fixture path required");
    let bytes = std::fs::read(path).unwrap();
    assert_eq!(sha256(&bytes), REAL_SHA);
    let b = official_bundle();
    let signer = SignerPin {
        san: REAL_SAN,
        digest: "cd3f2ad064fbeca17d330e321fef0591eaa0fea5",
    };
    let result = require_crypto(&bytes, &b, signer).unwrap();
    assert_eq!(
        check_signer(&result, signer, Component::Clip, &example().proof),
        Err(Rejection::WrongSigner)
    );
}

#[test]
fn no_unsigned_or_out_of_window_signing_time() {
    let v = official_verifier();
    let digest = Sha256Hash::from_hex(REAL_SHA).unwrap();
    let p = VerificationPolicy::new(IdentityMatcher::Uri(REAL_SAN.into()), ISSUER);
    let mut b: Value = serde_json::from_str(REAL_GH).unwrap();
    b["verificationMaterial"]["tlogEntries"][0]["integratedTime"] = json!("1");
    if let Ok(b) = Bundle::from_json(&b.to_string()) {
        assert!(v.verify(digest, &b, &p).is_err());
    }
    let mut b: Value = serde_json::from_str(REAL_GH).unwrap();
    b["verificationMaterial"]["tlogEntries"][0]
        .as_object_mut()
        .unwrap()
        .remove("integratedTime");
    b["verificationMaterial"]["tlogEntries"][0]
        .as_object_mut()
        .unwrap()
        .remove("inclusionPromise");
    b["verificationMaterial"]
        .as_object_mut()
        .unwrap()
        .remove("timestampVerificationData");
    if let Ok(b) = Bundle::from_json(&b.to_string()) {
        assert!(v.verify(digest, &b, &p).is_err());
    }
}
