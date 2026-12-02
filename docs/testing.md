# Testing

The gate is `scripts/check/rust.sh`, run by CI in the dev box's image; run it with `sh scripts/dev/box sh scripts/check/rust.sh`. Every tool runs with its full rule set and the tree holds zero findings.

| You are testing | Write | Where |
|---|---|---|
| Logic: parsing the tool's output or config, the model, decisions | A unit test (`#[cfg(test)] mod tests`) | next to the code in `crates/core` |
| Calling the tool (a command, D-Bus, a socket) | A test against a fake that behaves like the tool, behind a trait `core` owns | `crates/core` |
| A bridge | Nothing beyond `core`'s tests while it only converts and forwards; if it holds logic, move the logic to `core` | |
| The UI | Run the app in the box and look; `qmllint` catches type and import errors | `crates/app/qml` |
| The Flatpak's crate list, manifest and metainfo | `sh scripts/dev/box sh scripts/check/flatpak.sh` (CI runs it); `sh scripts/package/flatpak.sh --bundle` builds it offline | `scripts/check/flatpak.sh`, `packaging/flatpak/` |
| The packaging files (desktop file, helper unit, polkit policy, D-Bus configuration) | `sh scripts/dev/box sh scripts/check/packaging.sh` (CI runs it); CI also builds and tries the Fedora package when a pull request touches the packaging (the build in the image `scripts/package/ci-image.sh` builds, the try on the bare Fedora image) | `scripts/check/packaging.sh`, `packaging/helper/` |
| The release and packaging scripts (version check, `tag.sh` promotion and `origin/master` check, `newest.sh`, `metainfo.sh`, `checksums.sh`, `sbom.sh`, the `rust-version` match, pinned images, `extract.sh`) | A case in `scripts/check/scripts.sh`, which runs them in a throwaway git repository: `sh scripts/dev/box sh scripts/check/scripts.sh` (CI runs it) | `scripts/check/scripts.sh` |
| The crates' advisories, licences and sources | `sh scripts/dev/box cargo deny --locked check` (CI runs it; the rules are in `deny.toml`) | `deny.toml` |
| A package's runtime dependencies | `sh scripts/package/smoke.sh <target> [arch]` after `run.sh`: installs it in a fresh container and starts the app | `scripts/package/deps.sh`, `packaging/package.env` |

## Coverage
`scripts/check/coverage.sh` (CI runs it after `rust.sh`, skipped while the pull request is `WIP:`) measures the line coverage of `crates/core` with cargo-llvm-cov and fails below a floor, 85% (87.4% when it was set). `app` is bridges and `helper` is thin, so neither counts. Run it with `sh scripts/dev/box sh scripts/check/coverage.sh`; the per-file table shows where the lines are untested. Raise the floor when coverage grows; a change that lowers it needs the tests that bring it back.

No mocking libraries: write a fake that behaves like the real thing.

A fake on a socket pair serves its interfaces as its connection is built (`serve_at` on the builder, as `crates/core/src/desktop/tests/fake.rs` does): served afterwards, a call that comes first is dropped and the test waits for its answer forever. A test that waits for a signal bounds the wait (`within` there), so a signal that never comes fails the test instead of hanging the run.

## Hunting a bug
1. Reproduce it in a failing test in `crates/core`.
2. Fix the code until it passes, and keep the test.
