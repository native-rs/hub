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
        json!({"id": p.repo_id, "full_name": p.repo, "private": false, "fork":false, "default_branch":"main",
            "owner":{"id": OWNER_ID,"login": OWNER}}),
        json!({"id": p.release_id, "tag_name": p.tag, "target_commitish": p.commit,
        "draft": false, "prerelease": false, "published_at": "2026-12-22T00:00:00Z",
        "assets":[
            asset(p,p.asset_id,&p.asset,&p.asset_sha256,p.asset_bytes),
            asset(p,p.asset_id+10,MANIFEST,&sha256(EXAMPLE),EXAMPLE.len() as u64),
            asset(p,p.asset_id+11,BUNDLE,&sha256(b"synthetic bundle bytes"),b"synthetic bundle bytes".len() as u64)
        ]}),
        json!({"ref":format!("refs/tags/{}",p.tag),"object":{"type":"commit","sha":p.commit}}),
    ]
}
fn check(pubdata: &[Value; 3]) -> Result<(), Rejection> {
    let [a, b, c] = pubdata.clone().map(|x| serde_json::to_vec(&x).unwrap());
    check_public(
        PublicMetadata {
            repository: &a,
            release: &b,
            tag_ref: &c,
        },
        &example().proof,
        EXAMPLE,
        b"synthetic bundle bytes",
    )
}

#[test]
fn missing_signer_never_creates_live_authority() {
    // Even ideal-looking synthetic metadata and a historical exact PE proof
    // cannot add a runtime owner without the pinned real signer.
    let [a, b, c] = public().map(|x| serde_json::to_vec(&x).unwrap());
    let r = verify_release_with_signer(
        None,
        Component::Clip,
        "0.9.9",
        PublicMetadata {
            repository: &a,
            release: &b,
            tag_ref: &c,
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
        ("stage_job", json!(0)),
        ("stage_artifact", json!(0)),
        ("stage_sha256", json!("0")),
        ("stage_receipt_sha256", json!("0")),
        ("stage_job", json!(example().proof.attestation_job)),
        ("stage_artifact", json!(example().proof.attestation_artifact)),
        ("stage_sha256", json!(example().proof.attestation_sha256)),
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
    let variants: [(usize, &str, Value); 17] = [
        (0, "id", json!(1)),
        (0, "full_name", json!("native-rs/foreign")),
        (0, "private", json!(true)),
        (0, "fork", json!(true)),
        (0, "default_branch", json!("other")),
        (1, "id", json!(1)),
        (1, "draft", json!(true)),
        (1, "prerelease", json!(true)),
        (1, "tag_name", json!("v0.9.10")),
        (1, "target_commitish", json!("main")),
        (1, "published_at", Value::Null),
        (2, "object", json!({"type":"commit","sha":"0000000000000000000000000000000000000000"})),
        (2, "ref", json!("refs/heads/v0.9.9")),
        (2, "ref", json!("refs/tags/v0.9.10")),
        (2, "object", json!({"type":"tag","sha":example().proof.commit})),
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

#[test]
fn genuine_native_sdk_reusable_canary_verifies_but_grants_no_release_authority() {
    // Official hosted keyless probe, explicitly non-authoritative.
    const DATA: &[u8] = include_bytes!("../tests/fixtures/native.binding-signing-canary.v1.json");
    const SIGNATURE: &str =
        include_str!("../tests/fixtures/native.binding-signing-canary.v1.sigstore.json");
    let signer = SignerPin {
        san: "https://github.com/native-rs/sdk/.github/workflows/keyless-canary-reusable.yml@0eff358be3b84ab7bdb9796a18cbc0f2654a2589",
        digest: "0eff358be3b84ab7bdb9796a18cbc0f2654a2589",
    };
    assert_eq!(
        sha256(DATA),
        "dd340bdd41e5ca5cac3847c2b97f630cefa4677c63dbdb295eebf62a823ae321"
    );
    assert_eq!(
        sha256(SIGNATURE.as_bytes()),
        "541193426f62e4e18ff6469223bf43d81028126f04d82732756d44ddab09a526"
    );
    let b = Bundle::from_json(SIGNATURE).unwrap();
    require_statement(&b, "native.binding-signing-canary.v1.json", &sha256(DATA)).unwrap();
    let result = require_crypto(DATA, &b, signer).unwrap();
    let claims = &result.certificate().unwrap().ci_claims;
    assert_eq!(claims.build_signer_uri.as_deref(), Some(signer.san));
    assert_eq!(claims.build_signer_digest.as_deref(), Some(signer.digest));
    assert_eq!(
        claims.source_repository_uri.as_deref(),
        Some("https://github.com/native-rs/sdk")
    );
    assert_eq!(
        claims.source_repository_identifier.as_deref(),
        Some("1491169353")
    );
    assert_eq!(
        claims.source_repository_owner_identifier.as_deref(),
        Some("367345899")
    );
    assert_eq!(
        claims.source_repository_digest.as_deref(),
        Some("e414b102104fe5979eac160d12ecf9c8ab5d654c")
    );
    assert_eq!(
        claims.build_config_digest.as_deref(),
        Some("e414b102104fe5979eac160d12ecf9c8ab5d654c")
    );
    assert_eq!(
        claims.build_config_uri.as_deref(),
        Some(
            "https://github.com/native-rs/sdk/.github/workflows/keyless-canary-caller.yml@refs/heads/security/binding-signature-canary"
        )
    );
    assert_eq!(
        claims.source_repository_ref.as_deref(),
        Some("refs/heads/security/binding-signature-canary")
    );
    assert_eq!(claims.build_trigger.as_deref(), Some("push"));
    assert_eq!(claims.runner_environment.as_deref(), Some("github-hosted"));
    assert_eq!(
        claims.run_invocation_uri.as_deref(),
        Some("https://github.com/native-rs/sdk/actions/runs/51518464492/attempts/1")
    );
    assert_eq!(
        claims.source_repository_visibility_at_signing.as_deref(),
        Some("public")
    );
    // A genuine signature from the same organization does NOT make this caller,
    // test schema or subject a Native component release. Three independent
    // policy boundaries reject it.
    assert!(require_statement(&b, MANIFEST, &sha256(DATA)).is_err());
    assert!(decode_manifest(DATA, Component::Clip, "0.9.10").is_err());
    assert_eq!(
        check_signer(&result, signer, Component::Clip, &example().proof),
        Err(Rejection::WrongSigner)
    );
    assert_eq!(
        check_signer(&result, signer, Component::Srez, &example().proof),
        Err(Rejection::WrongSigner)
    );
    let mut tampered = DATA.to_vec();
    tampered.push(b' ');
    assert!(require_crypto(&tampered, &b, signer).is_err());
}


#[test]
fn genuine_srez_handoff_rehearsal_never_produces_release_authority() {
    // Genuine same-repository certificate and real installer/PE evidence from
    // the non-authorizing end-to-end handoff. The distinct test subject,
    // branch, caller and signer must not become production authority.
    const DATA: &[u8] = include_bytes!("../tests/fixtures/native.binding-handoff-canary.v1.json");
    const SIG: &str = include_str!("../tests/fixtures/native.binding-handoff-canary.v1.sigstore.json");
    let signer = SignerPin {
        san: "https://github.com/native-rs/sdk/.github/workflows/binding-handoff-rehearsal.yml@57cab52fb99c7e159f3c016d4abea1f212c377d5",
        digest: "57cab52fb99c7e159f3c016d4abea1f212c377d5",
    };
    assert_eq!(sha256(DATA), "865896a5a26f48a4bd950ce7d70421fb42bf6b5dc2a3a9b0a2a28adcfb5ad086");
    assert_eq!(sha256(SIG.as_bytes()), "3ee9cf43f67a8bfc6e0d07355a3d301213b4d58bf308c60eff5d5deec5212649");
    let bundle = Bundle::from_json(SIG).unwrap();
    require_statement(&bundle, "native.binding-handoff-canary.v1.json", &sha256(DATA)).unwrap();
    let result = require_crypto(DATA, &bundle, signer).unwrap();
    let claims = &result.certificate().unwrap().ci_claims;
    assert_eq!(claims.build_signer_uri.as_deref(), Some(signer.san));
    assert_eq!(claims.build_signer_digest.as_deref(), Some(signer.digest));
    assert_eq!(claims.source_repository_uri.as_deref(), Some("https://github.com/native-rs/srez"));
    assert_eq!(claims.source_repository_identifier.as_deref(), Some("1491166455"));
    assert_eq!(claims.source_repository_owner_identifier.as_deref(), Some("367345899"));
    assert_eq!(claims.source_repository_digest.as_deref(), Some("671f43b4068282e12ed366742fa475487cf83a04"));
    assert_eq!(claims.source_repository_ref.as_deref(), Some("refs/heads/ci/binding-handoff-rehearsal"));
    assert_eq!(claims.build_config_uri.as_deref(), Some("https://github.com/native-rs/srez/.github/workflows/binding-handoff-rehearsal.yml@refs/heads/ci/binding-handoff-rehearsal"));
    assert_eq!(claims.run_invocation_uri.as_deref(), Some("https://github.com/native-rs/srez/actions/runs/51533707316/attempts/1"));
    assert_eq!(claims.runner_environment.as_deref(), Some("github-hosted"));
    assert_eq!(claims.source_repository_visibility_at_signing.as_deref(), Some("public"));

    let doc: Value = serde_json::from_slice(DATA).unwrap();
    assert_eq!(doc["authority"], false);
    assert_eq!(doc["read_only_draft_visible"], false);
    assert_ne!(doc["original_draft_commit"], doc["proof"]["commit"]);
    assert_eq!(doc["proof"]["stage_artifact"], 17746598376_u64);
    assert_eq!(doc["proof"]["attestation_artifact"], 17746554130_u64);
    // The test payload omits the production prerelease field intentionally.
    // Add it only to an UNSIGNED structural claim, to test that even its
    // correct source repository identity fails production caller policy.
    let mut untrusted = doc["proof"].clone();
    untrusted["prerelease"] = json!(false);
    let p: Proof = serde_json::from_value(untrusted).unwrap();
    assert_eq!(check_signer(&result, signer, Component::Srez, &p), Err(Rejection::WrongSigner));
    let production_candidate = SignerPin {
        san: "https://github.com/native-rs/sdk/.github/workflows/release-binding-attest.yml@ead52698112592b8d5b1f03f4234eea478f3d260",
        digest: "ead52698112592b8d5b1f03f4234eea478f3d260",
    };
    assert!(require_crypto(DATA, &bundle, production_candidate).is_err());
    assert!(require_statement(&bundle, MANIFEST, &sha256(DATA)).is_err());
    assert!(decode_manifest(DATA, Component::Srez, "0.1.29").is_err());
}


#[test]
fn actual_public_srez_signature_passes_reviewed_production_policy() {
    // Genuine stable public release and exact separately downloaded signed
    // pair. Exercise the private exact-pin policy before global activation,
    // never grant authority from a test or from incomplete package QA.
    let candidate = SignerPin {
        san: "https://github.com/native-rs/sdk/.github/workflows/release-binding-attest.yml@ead52698112592b8d5b1f03f4234eea478f3d260",
        digest: "ead52698112592b8d5b1f03f4234eea478f3d260",
    };
    const MANIFEST_BYTES: &[u8] = include_bytes!("../tests/fixtures/native-srez-0130/native.binding-release.v1.json");
    const BUNDLE_BYTES: &[u8] = include_bytes!("../tests/fixtures/native-srez-0130/native.binding-release.v1.sigstore.json");
    assert_eq!(sha256(MANIFEST_BYTES),"4abd69db6c421c3e4c3d2c77e6a7b929fa3bbeb304fd6a82067c870b38e35d5e");
    assert_eq!(sha256(BUNDLE_BYTES),"88d665f4be86b6d2118e40aa56217be8a212abde46e72a89fdc8844df66a023b");
    let checked = verify_release_with_signer(
        Some(candidate), Component::Srez, "0.1.30",
        PublicMetadata {
            repository: include_bytes!("../tests/fixtures/native-srez-0130/repository.json"),
            release: include_bytes!("../tests/fixtures/native-srez-0130/release.json"),
            tag_ref: include_bytes!("../tests/fixtures/native-srez-0130/tag_ref.json"),
        },
        MANIFEST_BYTES, BUNDLE_BYTES,
    ).expect("actual public Srez release proof must verify against exact production signer");
    assert_eq!(checked.proof().release_id, 495778784);
    assert_eq!(checked.proof().asset_id, 933077930);
    assert_eq!(checked.proof().stage_artifact, 17746704818);
    assert_eq!(checked.proof().attestation_artifact, 17748226574);
    assert_eq!(checked.proof().exe_sha256,"e23b03a69df5d438c9f5f15931eadf64b22440739729b6add9ea2029dac59e47");
}

// Fixture bytes are the actual published metadata and exact signed assets.
// Only used in tests; no version or release proof is embedded in the binary.
fn real_release_acceptance(
    component: Component,
    version: &str,
    repository: &[u8],
    release: &[u8],
    tag_ref: &[u8],
    manifest: &[u8],
    bundle: &[u8],
) {
    let checked = verify_release(
        component,
        version,
        PublicMetadata { repository, release, tag_ref },
        manifest,
        bundle,
    ).expect("actual separately published, signed Native release must verify");
    let proof = checked.proof();
    assert_eq!(proof.component, component.pin().component);
    assert_eq!(proof.tag, format!("v{version}"));
    assert!(proof.attestation_artifact > 0 && proof.attestation_attempt > 0);
    assert!(proof.stage_artifact > 0 && proof.stage_artifact != proof.attestation_artifact);
    assert_ne!(proof.stage_job, proof.attestation_job);
    assert_ne!(proof.stage_sha256, proof.attestation_sha256);

    let original_release: Value = serde_json::from_slice(release).unwrap();
    let original_tag: Value = serde_json::from_slice(tag_ref).unwrap();
    let original_repo: Value = serde_json::from_slice(repository).unwrap();
    let check = |repo: &Value, rel: &Value, tag: &Value, m: &[u8], b: &[u8]| {
        let r = serde_json::to_vec(repo).unwrap();
        let a = serde_json::to_vec(rel).unwrap();
        let t = serde_json::to_vec(tag).unwrap();
        verify_release(component, version, PublicMetadata{repository: &r, release: &a, tag_ref: &t},m,b).err()
    };
    let mut repo = original_repo.clone();
    repo["owner"]["id"] = json!(1);
    assert_eq!(check(&repo,&original_release,&original_tag,manifest,bundle),Some(Rejection::WrongPublicRelease));
    let mut tag = original_tag.clone();
    tag["ref"] = json!(format!("refs/heads/v{version}"));
    assert_eq!(check(&original_repo,&original_release,&tag,manifest,bundle),Some(Rejection::WrongPublicRelease));
    let mut tag = original_tag.clone();
    tag["object"]["type"] = json!("tag");
    assert_eq!(check(&original_repo,&original_release,&tag,manifest,bundle),Some(Rejection::WrongPublicRelease));
    let mut rel = original_release.clone();
    rel["assets"].as_array_mut().unwrap().retain(|a| a["name"] != BUNDLE);
    assert_eq!(check(&original_repo,&rel,&original_tag,manifest,bundle),Some(Rejection::WrongArtifact));
    let mut rel = original_release.clone();
    rel["assets"].as_array_mut().unwrap().iter_mut().find(|a| a["name"]==proof.asset).unwrap()["id"]=json!(proof.asset_id+1);
    assert_eq!(check(&original_repo,&rel,&original_tag,manifest,bundle),Some(Rejection::WrongArtifact));
    let mut rel = original_release.clone();
    rel["draft"] = json!(true);
    assert_eq!(check(&original_repo,&rel,&original_tag,manifest,bundle),Some(Rejection::WrongPublicRelease));

    // Even matching forged public metadata cannot make tampered bytes
    // valid under the genuine certificate and signed DSSE envelope.
    let with_asset_bytes = |name: &str, bytes: &[u8]| {
        let mut r = original_release.clone();
        let a = r["assets"].as_array_mut().unwrap().iter_mut().find(|a| a["name"]==name).unwrap();
        a["size"]=json!(bytes.len());
        a["digest"]=json!(format!("sha256:{}",sha256(bytes)));
        r
    };
    let mut changed_manifest = manifest.to_vec();
    changed_manifest.push(b' ');
    let rel=with_asset_bytes(MANIFEST,&changed_manifest);
    assert_eq!(check(&original_repo,&rel,&original_tag,&changed_manifest,bundle),Some(Rejection::WrongStatement));

    let mut changed_bundle:Value=serde_json::from_slice(bundle).unwrap();
    let mut sig=changed_bundle["dsseEnvelope"]["signatures"][0]["sig"].as_str().unwrap().as_bytes().to_vec();
    sig[0]=if sig[0]==b'A' {b'B'} else {b'A'};
    changed_bundle["dsseEnvelope"]["signatures"][0]["sig"]=json!(String::from_utf8(sig).unwrap());
    let tampered=serde_json::to_vec(&changed_bundle).unwrap();
    let rel=with_asset_bytes(BUNDLE,&tampered);
    assert!(check(&original_repo,&rel,&original_tag,manifest,&tampered).is_some());

    let other=if component==Component::Clip {Component::Srez} else {Component::Clip};
    assert!(verify_release(other,version,PublicMetadata{repository,release,tag_ref},manifest,bundle).is_err());
    assert!(verify_release(component,"99.99.99",PublicMetadata{repository,release,tag_ref},manifest,bundle).is_err());
}
#[test]
fn actual_public_signed_clip_and_srez_use_one_immutable_signer() {
    assert!(provisioned());
    macro_rules! actual {
        ($folder:literal, $c:expr, $v:literal) => {
            real_release_acceptance(
                $c, $v,
                include_bytes!(concat!("../tests/fixtures/",$folder,"/repository.json")),
                include_bytes!(concat!("../tests/fixtures/",$folder,"/release.json")),
                include_bytes!(concat!("../tests/fixtures/",$folder,"/tag_ref.json")),
                include_bytes!(concat!("../tests/fixtures/",$folder,"/native.binding-release.v1.json")),
                include_bytes!(concat!("../tests/fixtures/",$folder,"/native.binding-release.v1.sigstore.json")),
            )
        };
    }
    actual!("native-clip-0912",Component::Clip,"0.9.12");
    actual!("native-srez-0130",Component::Srez,"0.1.30");
}
