# Hub 0.6.12: SDK hotkey ownership
The two rows in [the 0.6.12 snapshot](https://github.com/native-rs/hub/blob/v0.6.12/assets/runtime-binding.v1.json) are a deliberately fixed, reviewed set. They identify the official public release, installer asset and exact installed bytes from the real Windows installation; they neither grant consent nor replace the Windows defaults. No runtime catalogue or manifest can expand this table. It accepts a typed native-setup receipt, installed app path and ARP publisher for the same product, checks the executable SHA-256, and holds the verified paths through a single bounded Bridge call. Old/incompatible families keep existing catalogue routing. There are no added processes or system-policy edits.

- Clip native installer and exact tested executable: [GitHub verified release identity and installed proof](https://github.com/native-rs/clip/actions/runs/50475185297/job/155744888197).
- Srez native installer and exact tested executable: [GitHub verified release identity and installed proof](https://github.com/native-rs/srez/actions/runs/50475188891/job/155744899465).

Release gating uses the actual Hub Start shortcut and card menu on pinned official component binaries. It checks read-back preference and actual process behavior (Clip Win+V with synthetic input from the QA fixture, independent Srez Ctrl+Shift+F8, retained explicit consent, no policy/autorun changes), and OCR of Hub's reported results for both current and old releases, including unavailable and locked paths. An exact owned state from the real Srez receiver on Windows Server is **not** a physical Win+Shift+S test of Windows 11. Other installer families (Inno Clip, MSI/Srez wrapper) remain catalogue-only in this release.

The supported setup families/21 removal scenarios and 19 historical Hub upgrades stay mandatory. No migration to a different setup family, network catalogue or Shell changes.

For the current release line, see the [maintained compatibility table](reviewed-binding-rollover.md).
