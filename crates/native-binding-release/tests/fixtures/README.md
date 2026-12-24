# Public test fixtures, not production trust

* `manifest-structural-only.json` mirrors the existing exact historical Clip 0.9.9 row, adding a test attempt field. It is not signed and must never authorize a component.
* `gh-cli-attestation-3120304.sigstore.json` is the public GitHub CLI release attestation (2024-11-14, repository ID 212613049), fetched from its official GitHub attestation endpoint for subject SHA-256 `fdb77f31b8a6dd23c3fd858758d692a45f7fc76383e37d475bdcae038df92afc`. It is only an offline real cryptographic sample; its genuine signature must **not** give authority to a native-rs component. Official artifact: https://github.com/cli/cli/releases/download/v2.62.0/gh_2.62.0_macOS_arm64.zip . Source endpoint: https://api.github.com/repos/cli/cli/attestations/sha256:fdb77f31b8a6dd23c3fd858758d692a45f7fc76383e37d475bdcae038df92afc .

The optional test reads the exact public binary archive as inert bytes, checks SHA-256, verifies the signature offline and rejects it as a native-rs signer. Do not execute it. There are no keys, credentials or user files in the fixtures.

* `native.binding-signing-canary.v1.json` and its matching `native.binding-signing-canary.v1.sigstore.json`: genuine official hosted SDK non-authority signing probe ([run 51518464492](https://github.com/native-rs/sdk/actions/runs/51518464492), [artifact 17740413244](https://github.com/native-rs/sdk/actions/runs/51518464492/artifacts/17740413244), ZIP SHA-256 `5bbd281ee310eb6e86816ab1ca3e44ba5c6b5ec4c72ae391cafa5ff2e25f20d3`). Actual reusable signer was pinned at `0eff358be3b84ab7bdb9796a18cbc0f2654a2589`; the caller source commit was `e414b102104fe5979eac160d12ecf9c8ab5d654c`. Official GitHub CLI verification passed. The Rust fixture verifies exact manifest bytes and the real certificate claims offline, independently refusing to treat it as any Clip/Srez release. **Never install or authorize a component from this fixture, and never turn its signer into a production authority.**

The stage receipt identifiers/hashes in the structural-only parser fixture are synthetic non-authority placeholders. No published signed Native release ever used this fixture. Actual evidence and stage ZIP digests must come from the same real main-push run before provisioning.

## Genuine Srez non-authority handoff rehearsal

Exact [hosted rehearsal](https://github.com/native-rs/srez/actions/runs/51533707316)
six jobs green; signed artifact [17745844264](https://github.com/native-rs/srez/actions/runs/51533707316/artifacts/17745844264),
raw ZIP SHA-256 `c769c6d7516199409f0bc6af574f3dd22c422e17eafe8974e2fd1f00d6b606d2`.
The two unchanged bytes came from GitHub Actions. This was the old locked
draft's real stage artifact, independent Windows install, seal and genuine
test-only attestation; caller branch `ci/binding-handoff-rehearsal`, distinct
reusable test signer `57cab52fb99c7e159f3c016d4abea1f212c377d5`.
The source repository is really native-rs/srez, but the subject and authority
flag, branch, caller and signer are intentionally non-production. The final
job independently verified the signature and explicitly rejected production
authority; it reread all six old draft assets without mutation. No draft
became public. These bytes cannot authorize any installed component.

## Actual public signed Srez 0.1.30

[Official stable release 495778784](https://github.com/native-rs/srez/releases/tag/v0.1.30)
and [production run 51536642594](https://github.com/native-rs/srez/actions/runs/51536642594)
from main `82916afc2d8e118a5384c7636e020b8284fd84a8`.
The actual independently checked public metadata/manifest/bundle is in
`native-srez-0130/`. All eight public assets, source lock, genuine production
certificate and exact Stage ZIP 17746704818 plus independent Windows ZIP
17748226574 were separately verified. Native installer asset 933077930;
installed `Srez.exe` SHA-256 `e23b03a69df5d438c9f5f15931eadf64b22440739729b6add9ea2029dac59e47`.
Manifest SHA-256 `4abd69db6c421c3e4c3d2c77e6a7b929fa3bbeb304fd6a82067c870b38e35d5e`,
bundle SHA-256 `88d665f4be86b6d2118e40aa56217be8a212abde46e72a89fdc8844df66a023b`.
Actual stable signer `ead52698112592b8d5b1f03f4234eea478f3d260`. These fixtures
are used only by tests, not embedded installers or per-version runtime trust.

## Actual public signed Clip 0.9.12

[Official stable release 495857000](https://github.com/native-rs/clip/releases/tag/v0.9.12)
and [production run 51547972636](https://github.com/native-rs/clip/actions/runs/51547972636)
from main `52052d672f335c262bbb6ab861e7bd5a2079de71`.
The actual independently checked public metadata/manifest/bundle is in
`native-clip-0912/`. All six public assets, source lock, genuine production
certificate and exact Stage ZIP 17752063916 plus independent Windows ZIP
17753008269 were separately verified. Native installer asset 933423536;
installed `Buffer.exe` SHA-256 `7773772fa75b96633a6643ef1a82612c8384bb26d81b16f840af1215eeb19e10`.
Manifest SHA-256 `f5b884d2265cdc71c17368dd05877aad0778b6fa0c46ccf11f9c15a94caf4541`,
bundle SHA-256 `774d909b623f5a47f45c65e777893ad39be37ef8f7e0faa79a1baace79410f8c`.
Actual stable signer `ead52698112592b8d5b1f03f4234eea478f3d260`, identical
to the Srez production signer. Both real fixtures remain test-only; the
verifier authorizes compatible exact public proofs dynamically, not these
specific versions. Windows Server x64 verified the actual live binding;
Windows 11 ARM64 packaged installation at real 96/144 DPI passed but a
Microsoft WWAHost startup overlay prevented interactive panel/Win+V
testing. Windows 11 x64 interaction remains unverified.
