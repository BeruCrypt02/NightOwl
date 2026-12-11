# Contributing

Keep changes focused and explain the user-visible behavior and how you tested it.
Use English for source and documentation.

## Layout

- `src/catalog.rs`: settings, effects, trade-offs and source links.
- `src/engine.rs`: review, original-state records, apply and restore.
- `src/windows.rs`: native Windows access.
- `src/power.rs`: processor capability checks and power preferences.
- `src/ui.rs`: terminal interface and keyboard controls.
- `src/resident.rs`, `src/resident/`: preferences, game detection and tray lifecycle.
- `src/fps.rs`, `src/fps/`: PresentMon capture and the external ASCII overlay.
- `assets/`: photographed ASCII owl frames and source artwork.
- `tools/`: optional tools distributed with the release.
- `scripts/`: development and release utilities.

## Settings

A new setting needs a documented target, applicability check, effect and trade-off.
Preserve exact original values and absence, verify writes and retain recovery data
when restoration fails. Add tests for failure, conflict and interrupted recovery.

Do not add payment gates, automatic elevation, unverified downloads, blanket service
disabling, generic firmware writes or changes that weaken security and thermal
protections. Hardware information must come from the PC. Performance claims need
repeatable measurements.

## Checks

```text
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
```

Maintainer regression suites are kept separately from this production-source export.
Native Windows checks use disposable registry keys and temporary
files; do not change the runner's live services or power settings. Include relevant
test output in the pull request. Release tags must match Cargo's version.

Use original or properly licensed material and retain its notices. Never commit
credentials, recovery files or private hardware reports.
