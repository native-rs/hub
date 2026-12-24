# Public test fixtures, not production trust

* `manifest-structural-only.json` mirrors the existing exact historical Clip 0.9.9 row, adding a test attempt field. It is not signed and must never authorize a component.
* `gh-cli-attestation-3120304.sigstore.json` is the public GitHub CLI release attestation (2024-11-14, repository ID 212613049), fetched from its official GitHub attestation endpoint for subject SHA-256 `fdb77f31b8a6dd23c3fd858758d692a45f7fc76383e37d475bdcae038df92afc`. It is only an offline real cryptographic sample; its genuine signature must **not** give authority to a native-rs component. Official artifact: https://github.com/cli/cli/releases/download/v2.62.0/gh_2.62.0_macOS_arm64.zip . Source endpoint: https://api.github.com/repos/cli/cli/attestations/sha256:fdb77f31b8a6dd23c3fd858758d692a45f7fc76383e37d475bdcae038df92afc .

The optional test reads the exact public binary archive as inert bytes, checks SHA-256, verifies the signature offline and rejects it as a native-rs signer. Do not execute it. There are no keys, credentials or user files in the fixtures.
