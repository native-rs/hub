//! Strict verifier for the optional, separately published system-key authority.
//! This crate installs nothing and sends no IPC. It deliberately has no active
//! signer until a real, reviewed reusable workflow's certificate is observed.
//! Callers must still prove the installed registration and exact PE, hold the
//! original file locks, and require the app's own current binding reply.
use serde::Deserialize;
use sha2::{Digest, Sha256};
use sigstore_trust_root::{SIGSTORE_PRODUCTION_TRUSTED_ROOT, TrustedRoot};
use sigstore_types::{Bundle, MediaType, SignatureContent};
use sigstore_verify::{IdentityMatcher, VerificationPolicy, VerificationResult, Verifier};

const OWNER: &str = "native-rs";
const OWNER_ID: u64 = 367345899;
const MANIFEST: &str = "native.binding-release.v1.json";
const BUNDLE: &str = "native.binding-release.v1.sigstore.json";
const SCHEMA: &str = "native.binding-release.v1";
const ISSUER: &str = "https://token.actions.githubusercontent.com";
pub const MAX_MANIFEST: usize = 32 * 1024;
pub const MAX_BUNDLE: usize = 128 * 1024;
pub const MAX_METADATA: usize = 2 * 1024 * 1024;
const MAX_PACKAGE: u64 = 96 * 1024 * 1024;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Component {
    Clip,
    Srez,
}

#[derive(Clone, Copy)]
struct ComponentPin {
    component: &'static str,
    repo: &'static str,
    repo_id: u64,
    workflow: &'static str,
    protocol: &'static str,
    arp: &'static str,
    exe: &'static str,
    display: &'static str,
}

impl Component {
    fn pin(self) -> ComponentPin {
        match self {
            Self::Clip => ComponentPin {
                component: "native.clip",
                repo: "native-rs/clip",
                repo_id: 1491166842,
                workflow: ".github/workflows/windows.yml",
                protocol: "windows.clipboard.sync.v1",
                arp: "native.Clip.Preview_is1",
                exe: "Buffer.exe",
                display: "Clip",
            },
            Self::Srez => ComponentPin {
                component: "native.srez",
                repo: "native-rs/srez",
                repo_id: 1491166455,
                workflow: ".github/workflows/release.yml",
                protocol: "windows.snipping.sync.v1",
                arp: "native.Srez.Preview_is1",
                exe: "Srez.exe",
                display: "Srez",
            },
        }
    }

    /// Only these fixed public routes may supply release metadata to this
    /// verifier. The caller must enforce HTTPS, no tokens and no cross-host
    /// redirects for JSON; exact GitHub release-asset routes for binary bytes.
    pub fn repository(self) -> &'static str {
        self.pin().repo
    }
}

#[derive(Clone, Copy)]
struct SignerPin {
    // These are populated only after reviewing a real immutable reusable
    // workflow AND the actual Fulcio signing certificate from a hosted release.
    san: &'static str,
    digest: &'static str,
}

// No placeholder key, broad owner authorization or caller-provided signer.
const APPROVED_SIGNER: Option<SignerPin> = Some(SignerPin {
    san: "https://github.com/native-rs/sdk/.github/workflows/release-binding-attest.yml@ead52698112592b8d5b1f03f4234eea478f3d260",
    digest: "ead52698112592b8d5b1f03f4234eea478f3d260",
});

/// The pipeline has not yet been provisioned and reviewed for release signing.
/// This deliberate gate prevents even a speculative remote owner lookup in the
/// current staged Hub. Authority must be configured by a reviewed source change.
pub fn provisioned() -> bool {
    APPROVED_SIGNER.is_some()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rejection {
    NotProvisioned,
    TooLarge,
    BadManifest,
    WrongComponent,
    WrongPublicRelease,
    WrongArtifact,
    BadBundle,
    BadSignature,
    WrongSigner,
    WrongStatement,
}

/// Signed proof fields intentionally mirror the existing exact-version Hub
/// list. The attestation_* values refer to the real installed Windows
/// evidence ZIP, not the keyless bundle itself. The stage_* fields bind
/// the exact immutable three-member handoff verified and independently
/// installed in that same run/attempt, without giving signer draft writes.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Proof {
    pub component: String,
    pub protocol: String,
    pub repo: String,
    pub repo_id: u64,
    pub release_id: u64,
    pub tag: String,
    pub commit: String,
    pub prerelease: bool,
    pub family: String,
    pub arp: String,
    pub publisher: String,
    pub asset: String,
    pub asset_id: u64,
    pub asset_bytes: u64,
    pub asset_sha256: String,
    pub exe: String,
    pub exe_bytes: u64,
    pub exe_sha256: String,
    pub stage_job: u64,
    pub stage_artifact: u64,
    pub stage_sha256: String,
    pub stage_receipt_sha256: String,
    pub attestation_run: u64,
    pub attestation_attempt: u64,
    pub attestation_job: u64,
    pub attestation_artifact: u64,
    pub attestation_sha256: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    schema: String,
    sdk_rev: String,
    bridge_rev: String,
    proof: Proof,
}

/// Repository, exact tagged release and resolved commit JSON, fetched from the
/// pinned public API route in the same verification attempt. Never a URL
/// provided by the installed app or by the manifest itself.
pub struct PublicMetadata<'a> {
    pub repository: &'a [u8],
    pub release: &'a [u8],
    pub tag_ref: &'a [u8],
}

#[derive(Deserialize)]
struct GitHubOwner {
    id: u64,
    login: String,
}
#[derive(Deserialize)]
struct GitHubRepo {
    id: u64,
    full_name: String,
    private: bool,
    fork: bool,
    default_branch: String,
    owner: GitHubOwner,
}
#[derive(Deserialize)]
struct GitHubRelease {
    id: u64,
    tag_name: String,
    target_commitish: String,
    draft: bool,
    prerelease: bool,
    published_at: Option<String>,
    assets: Vec<GitHubAsset>,
}
#[derive(Deserialize)]
struct GitHubAsset {
    id: u64,
    name: String,
    state: String,
    size: u64,
    digest: String,
    browser_download_url: String,
}
#[derive(Deserialize)]
struct GitHubTagRef {
    #[serde(rename = "ref")]
    name: String,
    object: GitHubRefObject,
}
#[derive(Deserialize)]
struct GitHubRefObject {
    #[serde(rename = "type")]
    kind: String,
    sha: String,
}

/// Cannot be constructed from a manifest parse or from network metadata alone.
/// A verified proof is only a release identity, not ownership of a key.
pub struct VerifiedRelease {
    manifest: Manifest,
}
impl VerifiedRelease {
    pub fn proof(&self) -> &Proof {
        &self.manifest.proof
    }
    pub fn sdk_rev(&self) -> &str {
        &self.manifest.sdk_rev
    }
    pub fn bridge_rev(&self) -> &str {
        &self.manifest.bridge_rev
    }
}

fn hex_len(s: &str, n: usize) -> bool {
    s.len() == n && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// A plain three-component SemVer. Never accepts aliases, prefixes, pre-release
/// or build metadata in file names/URLs.
fn plain_version(v: &str) -> bool {
    v.len() <= 32
        && v.split('.').count() == 3
        && v.split('.').all(|n| {
            !n.is_empty()
                && n.bytes().all(|b| b.is_ascii_digit())
                && (n.len() == 1 || !n.starts_with('0'))
                && n.parse::<u32>().is_ok()
        })
}

fn sha256(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn decode_manifest(
    bytes: &[u8],
    component: Component,
    installed_version: &str,
) -> Result<Manifest, Rejection> {
    if bytes.len() > MAX_MANIFEST {
        return Err(Rejection::TooLarge);
    }
    let m: Manifest = serde_json::from_slice(bytes).map_err(|_| Rejection::BadManifest)?;
    let p = &m.proof;
    let c = component.pin();
    if m.schema != SCHEMA || !hex_len(&m.sdk_rev, 40) || !hex_len(&m.bridge_rev, 40) {
        return Err(Rejection::BadManifest);
    }
    if p.component != c.component
        || p.repo != c.repo
        || p.repo_id != c.repo_id
        || p.protocol != c.protocol
        || p.family != "native-setup"
        || p.publisher != "native."
        || p.arp != c.arp
        || p.exe != c.exe
        || p.prerelease
        || !plain_version(installed_version)
        || p.tag != format!("v{installed_version}")
        || p.asset != format!("{}-Preview-Setup-{installed_version}-x64.exe", c.display)
    {
        return Err(Rejection::WrongComponent);
    }
    if !hex_len(&p.commit, 40)
        || !hex_len(&p.asset_sha256, 64)
        || !hex_len(&p.exe_sha256, 64)
        || !hex_len(&p.attestation_sha256, 64)
        || !hex_len(&p.stage_sha256, 64)
        || !hex_len(&p.stage_receipt_sha256, 64)
        || p.stage_job == 0
        || p.stage_artifact == 0
        || p.stage_job == p.attestation_job
        || p.stage_artifact == p.attestation_artifact
        || p.stage_sha256 == p.attestation_sha256
        || p.release_id == 0
        || p.asset_id == 0
        || p.attestation_run == 0
        || p.attestation_attempt == 0
        || p.attestation_job == 0
        || p.attestation_artifact == 0
        || !(1..=MAX_PACKAGE).contains(&p.asset_bytes)
        || !(1..=MAX_PACKAGE).contains(&p.exe_bytes)
    {
        return Err(Rejection::BadManifest);
    }
    Ok(m)
}

fn exact_asset<'a>(
    r: &'a GitHubRelease,
    name: &str,
    repo: &str,
    digest: &str,
    size: u64,
) -> Result<&'a GitHubAsset, Rejection> {
    let mut m = r.assets.iter().filter(|a| a.name == name);
    let a = m.next().ok_or(Rejection::WrongArtifact)?;
    if m.next().is_some()
        || a.id == 0
        || a.state != "uploaded"
        || a.size != size
        || a.digest != format!("sha256:{digest}")
        || a.browser_download_url
            != format!(
                "https://github.com/{repo}/releases/download/{}/{name}",
                r.tag_name
            )
    {
        return Err(Rejection::WrongArtifact);
    }
    Ok(a)
}

fn check_public(
    metadata: PublicMetadata<'_>,
    p: &Proof,
    manifest_bytes: &[u8],
    bundle_bytes: &[u8],
) -> Result<(), Rejection> {
    if [metadata.repository, metadata.release, metadata.tag_ref]
        .iter()
        .any(|b| b.len() > MAX_METADATA)
    {
        return Err(Rejection::TooLarge);
    }
    let repo: GitHubRepo =
        serde_json::from_slice(metadata.repository).map_err(|_| Rejection::WrongPublicRelease)?;
    let r: GitHubRelease =
        serde_json::from_slice(metadata.release).map_err(|_| Rejection::WrongPublicRelease)?;
    let tag: GitHubTagRef =
        serde_json::from_slice(metadata.tag_ref).map_err(|_| Rejection::WrongPublicRelease)?;
    if repo.id != p.repo_id
        || repo.full_name != p.repo
        || repo.private
        || repo.fork
        || repo.default_branch != "main"
        || repo.owner.id != OWNER_ID
        || repo.owner.login != OWNER
        || r.id != p.release_id
        || r.tag_name != p.tag
        || r.target_commitish != p.commit
        // An exact lightweight refs/tags route, never /commits/{tag}
        // (which can also resolve a same-named branch).
        || tag.name != format!("refs/tags/{}", p.tag)
        || tag.object.kind != "commit"
        || tag.object.sha != p.commit
        || r.draft
        || r.prerelease
        || !r.published_at.as_ref().is_some_and(|s| !s.is_empty())
    {
        return Err(Rejection::WrongPublicRelease);
    }
    let setup = exact_asset(&r, &p.asset, &p.repo, &p.asset_sha256, p.asset_bytes)?;
    let manifest = exact_asset(
        &r,
        MANIFEST,
        &p.repo,
        &sha256(manifest_bytes),
        manifest_bytes.len() as u64,
    )?;
    let bundle = exact_asset(
        &r,
        BUNDLE,
        &p.repo,
        &sha256(bundle_bytes),
        bundle_bytes.len() as u64,
    )?;
    if setup.id != p.asset_id
        || setup.id == manifest.id
        || setup.id == bundle.id
        || manifest.id == bundle.id
    {
        return Err(Rejection::WrongArtifact);
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Statement {
    #[serde(rename = "_type")]
    kind: String,
    #[serde(rename = "predicateType")]
    predicate_type: String,
    subject: Vec<Subject>,
    predicate: serde_json::Value,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Subject {
    name: String,
    digest: SubjectDigest,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SubjectDigest {
    sha256: String,
}

fn require_statement(bundle: &Bundle, filename: &str, expected_sha: &str) -> Result<(), Rejection> {
    // Strict official public-good signature format. No raw public-key or
    // unsupported older bundle fallback, no opaque multi-subject provenance.
    if bundle.media_type != MediaType::Bundle0_3 {
        return Err(Rejection::BadBundle);
    }
    let SignatureContent::DsseEnvelope(env) = &bundle.content else {
        return Err(Rejection::BadBundle);
    };
    if env.payload_type != "application/vnd.in-toto+json"
        || env.payload.as_bytes().len() > MAX_BUNDLE
    {
        return Err(Rejection::WrongStatement);
    }
    let s: Statement =
        serde_json::from_slice(env.payload.as_bytes()).map_err(|_| Rejection::WrongStatement)?;
    if s.kind != "https://in-toto.io/Statement/v1"
        || s.predicate_type != "https://slsa.dev/provenance/v1"
        || !s.predicate.is_object()
        || s.subject.len() != 1
        || s.subject[0].name != filename
        || s.subject[0].digest.sha256 != expected_sha
        || !hex_len(expected_sha, 64)
    {
        return Err(Rejection::WrongStatement);
    }
    Ok(())
}

fn require_crypto(
    manifest_bytes: &[u8],
    bundle: &Bundle,
    signer: SignerPin,
) -> Result<VerificationResult, Rejection> {
    // Pin the reviewed Sigstore public-good trust root. Never trust a root
    // transported alongside the release, or GitHub private/relaxed modes.
    let root = TrustedRoot::from_json(SIGSTORE_PRODUCTION_TRUSTED_ROOT)
        .map_err(|_| Rejection::BadSignature)?;
    let verifier = Verifier::new(&root).map_err(|_| Rejection::BadSignature)?;
    let policy = VerificationPolicy::new(IdentityMatcher::Uri(signer.san.to_owned()), ISSUER);
    let result = verifier
        .verify(manifest_bytes, bundle, &policy)
        .map_err(|_| Rejection::BadSignature)?;
    // These do not replace the strict policy. Assert all evidence flags and
    // authenticated signing-time data were really produced.
    if !result.certificate_verified()
        || !result.sct_verified()
        || !result.tlog_verified()
        || !result.identity_policy_checked()
        || result.verified_timestamps().is_empty()
    {
        return Err(Rejection::BadSignature);
    }
    Ok(result)
}

fn check_signer(
    result: &VerificationResult,
    signer: SignerPin,
    component: Component,
    p: &Proof,
) -> Result<(), Rejection> {
    let cert = result.certificate().ok_or(Rejection::WrongSigner)?;
    check_claims(&cert.ci_claims, signer, component, p)
}

fn check_claims(
    ci: &sigstore_crypto::FulcioCiClaims,
    signer: SignerPin,
    component: Component,
    p: &Proof,
) -> Result<(), Rejection> {
    let pin = component.pin();
    let repo_uri = format!("https://github.com/{}", pin.repo);
    let caller = format!("{repo_uri}/{}@refs/heads/main", pin.workflow);
    let run_uri = format!(
        "{repo_uri}/actions/runs/{}/attempts/{}",
        p.attestation_run, p.attestation_attempt
    );
    if ci.build_signer_uri.as_deref() != Some(signer.san)
        || ci.build_signer_digest.as_deref() != Some(signer.digest)
        || ci.runner_environment.as_deref() != Some("github-hosted")
        || ci.source_repository_uri.as_deref() != Some(repo_uri.as_str())
        || ci.source_repository_identifier.as_deref() != Some(pin.repo_id.to_string().as_str())
        || ci.source_repository_owner_uri.as_deref() != Some("https://github.com/native-rs")
        || ci.source_repository_owner_identifier.as_deref() != Some(OWNER_ID.to_string().as_str())
        || ci.source_repository_ref.as_deref() != Some("refs/heads/main")
        || ci.source_repository_digest.as_deref() != Some(p.commit.as_str())
        || ci.source_repository_visibility_at_signing.as_deref() != Some("public")
        || ci.build_trigger.as_deref() != Some("push")
        || ci.build_config_uri.as_deref() != Some(caller.as_str())
        || ci.build_config_digest.as_deref() != Some(p.commit.as_str())
        || ci.run_invocation_uri.as_deref() != Some(run_uri.as_str())
    {
        return Err(Rejection::WrongSigner);
    }
    Ok(())
}

/// Verify a separately downloaded stable release. The caller must have obtained
/// the metadata from the fixed public endpoints for this component/installed tag
/// in this attempt (not a stale on-disk cached approval). Network errors or
/// unavailable metadata keep Hub in catalogue-only mode. There is deliberately
/// no API to select a signer from manifest data or caller input.
///
/// This checks the release, not the current process or its permission to own
/// Win+V/Win+Shift+S; the existing installed file guard and Bridge/app checks
/// remain mandatory. No proof can write or infer the user's local consent.
pub fn verify_release(
    component: Component,
    installed_version: &str,
    metadata: PublicMetadata<'_>,
    manifest_bytes: &[u8],
    bundle_bytes: &[u8],
) -> Result<VerifiedRelease, Rejection> {
    verify_release_with_signer(APPROVED_SIGNER, component, installed_version, metadata, manifest_bytes, bundle_bytes)
}

// Private policy seam: no public API accepts a caller-selected trust anchor.
// Keep the negative no-authority test even after real production provisioning.
fn verify_release_with_signer(
    signer: Option<SignerPin>,
    component: Component,
    installed_version: &str,
    metadata: PublicMetadata<'_>,
    manifest_bytes: &[u8],
    bundle_bytes: &[u8],
) -> Result<VerifiedRelease, Rejection> {
    let signer = signer.ok_or(Rejection::NotProvisioned)?;
    if bundle_bytes.is_empty() || bundle_bytes.len() > MAX_BUNDLE {
        return Err(Rejection::BadBundle);
    }
    let manifest = decode_manifest(manifest_bytes, component, installed_version)?;
    let p = &manifest.proof;
    check_public(metadata, p, manifest_bytes, bundle_bytes)?;
    let bundle =
        Bundle::from_json(std::str::from_utf8(bundle_bytes).map_err(|_| Rejection::BadBundle)?)
            .map_err(|_| Rejection::BadBundle)?;
    require_statement(&bundle, MANIFEST, &sha256(manifest_bytes))?;
    let result = require_crypto(manifest_bytes, &bundle, signer)?;
    check_signer(&result, signer, component, p)?;
    Ok(VerifiedRelease { manifest })
}

#[cfg(test)]
mod tests;
