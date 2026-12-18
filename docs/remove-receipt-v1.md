# Hub removal receipt v1: proposed reader, **not an updater**

This is a non-production compatibility test. Nothing is imported by Hub.exe. No SDK
producer is activated and no new system, registry, installer or uninstaller calls are made.
Published Hub 0.6.8 still uses its existing component registration checks and fixed legacy
uninstaller names/switches; an old reader does not understand this format.

## Wire contract

Exactly 64 bytes: magic `NATIVE-REMOVE` + NUL (14), version `1` (1), component (1:
Peek=1, Find=2, Disk=3), a nonzero 16-byte generation, and 32 bytes of SHA-256 of the
**whole** installed removal executable. The known catalog ID is a separate input, not
selected by the record. Parsing reads at most 65 bytes and rejects trailing data.

The reserved namespace is `.native-remove`. Its `active` record contains **no path,
arguments or command**. An individual generation's name is exactly `g-` followed by
32 lowercase hex digits. Only the fixed executable name `Uninstall.exe` is part of the
proposal. Neither matching the receipt's digest with a file nor parsing a valid record
establishes install ownership or permission to launch.

## Classifications returned in tests

- Whole namespace proven absent **and** independently established legacy install of this
  component: keep that component's existing legacy checks. A failure to read, or an active
  file missing inside an existing directory, never counts as a missing namespace.
- Exact independently recorded component, generation and digest: *metadata matches only*.
  This isn't a launch instruction; `classify` returns no pathname or argv.
- Unknown layout, no independent current inventory, uncertain root/object observation,
  wrong component or outdated generation: refuse. Never downgrade to the legacy name.

The test-only inventory is an input contract, **not** a production source of trust.
Before considering a real route, implement a trusted update inventory (including full
installed removal binary digest), same-user private roots, no-follow guarded objects/
single-link files, stable identity under the same lifecycle lock through use, migration
agreement with old readers and writers, and real Windows update/uninstall/reinstall QA.
A locked worker, manual removal, real Legacy/NSIS vs SDK behavior and Windows filesystem
proofs are not exercised by these protocol tests.

## Reproduce

From Hub root, run `cargo test --locked --test remove_receipt_contract`.
Alternatively use `rustc --edition 2024 -D warnings --test tests/remove_receipt_contract.rs -o <test-binary>`
and run that binary. The pinned golden vector was independently generated with the v1
producer-side compatibility model. The suite uses in-memory byte streams and does not
inspect or alter an installed application.

## Optional static Windows witness (QA only)

`cargo test --locked --manifest-path qa/receipt-observer/Cargo.toml` on Windows
runs separate tests on owned synthetic temp folders and ASCII-only marker files.
It compares observed NTFS volume/file IDs, requires non-reparse directories and
single-link regular files, checks exact fixture bytes by digest, and exercises the
known fixed legacy names. No real ARP entry, installed app or removal program is
opened. These tests are not a production authority or an end-to-end install/launch
test. Trust in ancestors, ACL checks, live mutation, held identity through launch,
cross-version coordination and full lifecycle rollback remain separate gates.
