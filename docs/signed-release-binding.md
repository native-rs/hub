# Release identity for live system-key control — staged, not enabled

Hub does not bundle component installers. Both packaging families contain Hub itself and license files; release discovery and download already use the public GitHub Releases endpoints and existing package/SHA checks. This design changes only how the installed, running Clip or Srez may be allowed to answer a live integration-binding request.

## Separate decisions

1. **Install/update:** use the component's actual stable Releases installer, same family, normal confirmation and existing transactional installer.
2. **Link:** change the component's integration marker, without starting it or changing its own keyboard preference.
3. **Live system-key feedback:** only an exact verified executable of a supported owner may receive the existing bounded Bridge request. The app still decides whether it owns the key, from its own persisted explicit choice and current state. Hub cannot grant consent. No generic IPC commands, process injection, startup changes, policy edits, new brokers, or integration for arbitrary repositories.

## Public release files

A new native-setup Clip or Srez release can carry two small optional files, separate from the EXE:

* `native.binding-release.v1.json`: `schema: native.binding-release.v1`, informational source revisions `sdk_rev` and `bridge_rev`, and `proof` mirroring the exact legacy row shape plus `attestation_attempt`.
* `native.binding-release.v1.sigstore.json`: the GitHub Artifact Attestation bundle. The DSSE in-toto SLSA v1 statement has exactly one subject, named `native.binding-release.v1.json`, with SHA-256 of the entire manifest byte sequence.

The proof binds fixed component, binding protocol, official repository name **and numeric ID**, native-setup family, installed ARP/publisher/exe identity, stable version and commit, release and EXE asset numeric IDs, exact setup/PE sizes and SHA-256, plus the independent Windows evidence run/attempt/job/artifact/SHA. Existing proof name conventions are retained; the installer itself is not a manifest member or a Hub asset.

## Signing workflow (SDK, separate change)

Use keyless GitHub Artifact Attestations: no native-rs private signing key in a repository or in Hub. The immutable reviewed reusable SDK workflow must accept only exact allowed component caller identities on the official public main push, not PR/fork/workflow-dispatch input or unrestricted repository name strings. It must independently install and exercise the exact release candidate on an isolated GitHub-hosted Windows runner using the pinned compatibility harness. A caller-uploaded JSON by itself is **not** independent evidence. The test job needs no OIDC signing permission, repository write permission or secrets; the separate signer must not execute installer code or accept an arbitrary caller-supplied path, digest, manifest, or artifact selection. The evidence must belong to the same run **and attempt**. Pin the workflow source and actions, validate the actual supported Bridge protocol and exact checked SDK/Bridge source revisions in the gate.

Release creation remains a draft until the exact installer, manifest and attestation have passed their gates. The publisher must verify the bundle before promoting the public release; an incompatible or unsigned version can still be installed normally, but it does not gain live-owner rights.

## Verification policy

The offline Rust verifier in `crates/native-binding-release` uses pinned Sigstore libraries and the packaged public-good trusted root. It requests a *specific* URI SAN and GitHub OIDC issuer; no broad owner matching or skipped certificate, SCT, transparency-log or signing-time verification. The signer certificate must bind:

* reviewer-approved immutable SDK reusable signer URI and build signer digest;
* pinned source repository and owner IDs and URIs, exact component caller workflow, official `refs/heads/main`, exact commit and build trigger;
* GitHub-hosted runner, public repository visibility, exact run/attempt URI.

All checks operate on verified certificate claims, never unsigned fields or self-asserted JSON metadata. The authenticated signing time must be inside certificate validity; an old short-lived certificate is not expected to remain currently valid. Rekor signed checkpoint/inclusion and signature checks are mandatory. Public root changes or a signing-workflow rotation require a reviewed new authority pin, not a component-version list change.

Before using an authority, the Hub worker must independently fetch bounded public repository, exact release tag and resolved tag commit metadata using its fixed GitHub routes. Verify all IDs, stable/non-draft state, exact immutable commit, unique uploaded assets, canonical URLs, external metadata digests and sizes. The downloaded manifest and bundle are checked byte-for-byte; the exact public setup metadata must match the signed proof. Neither an installed app nor a manifest supplies URLs, keys, trust roots, identities or permission scope. Fail closed on rate limits, offline/error, missing or malformed metadata, unknown protocol, unsigned/wrong signer or revoked/missing release. Do not silently downgrade after a verification mismatch or keep an indefinite on-disk cached approval.

## Runtime integration gate

Only a private-constructor VerifiedRelease from the strict verifier may enter the dynamic-owner path. The current approved exact historical list stays in place. Do not change the enable/disable link UI semantics or mark unsupported owners as confirmed.

Reuse the existing registered native-setup ARP check, exact install path/receipt, marker read guard and PE hash/size guard. Hold the read handles and original paths through the existing Bridge process/PID/installation check and bounded owner response. Before and after the request, re-read desired integration state and original installation; if changed, report unconfirmed. The installed version only selects its own proof, never the latest version's proof; rollback must have its own exact still-allowed public proof. Versions already in the static trust table never fall through to a dynamic authorization, including if registry version information changes between checks. Corrupt or mismatched installations cannot fall back to another proof. When dynamic authorization is unavailable, the marker still changes and the standalone app handles its own preference when it opens; never claim a key was released based on the marker alone.

The staged Hub integration launches one bounded lookup per supported owner only in response to an explicit link action, not in the GPUI renderer or a persistent background service. It never uses an indefinite approval cache. Repeated clicks for the same installation coalesce to the latest explicit desired state; a different version/path, installation or removal start, cancellation or expiration prevents a late result from applying. The worker applies only the final still-current action after the existing installed proof and Bridge checks. The footer only displays feedback for the latest user link action. A missing/expired proof must not issue live IPC. No embedded installer, user token, extra startup process, or user prompt per component version.

## What is actually implemented here

The Rust crate parses the release schema, strictly binds exact public metadata, verifies DSSE/Fulcio/Rekor with checks of all required certificate claims, and can never produce a dynamic owner proof while the approved real signer pin is absent. The Hub worker's fixed-route, bounded proof lookup and guarded integration path are also implemented but short-circuit before the network while the signer is unprovisioned. Historic exact approvals remain unchanged; no new runtime authority is active. The reusable signer candidate is tracked separately in SDK #52, with OIDC authority deliberately disabled. The GitHub CLI fixture is a genuine published external attestation used only to test cryptography; it must not authorize any native-rs component. Structural mock metadata is expressly not an attested release.

Before activating a production signer:
- obtain a real signed Native manifest from the reviewed reusable signer, observe its exact certificate claims and immutable signer identity; verify actual manifest bytes offline and against GitHub's official attestation verifier;
- pass wrong-owner, wrong-repo, fork, wrong caller, wrong signer digest, source commit, run/attempt, unsupported family/protocol, missing proof, changed setup/PE/receipt/path, modified signed metadata and revoked/deleted-release tests;
- test no consent, prior consent, real before/after Win+V or supported Srez receiver and standalone/fallback, raced update/rollback, mismatched install, and no shell dependency on disposable hosted Windows; retain existing honest status text;
- verify two distinct real signed versions using the same Hub binary to prove automatic release rollover, then ship only after the actual build, both native/Inno family lifecycle and visual tests pass.

This establishes publisher/identity/compatible-protocol evidence under the selected authority; it is not malware detection and cannot protect against a compromised trusted publisher or an administrator who can replace Hub itself. No implementation here claims actual Windows 11 behavior at an untested device.
