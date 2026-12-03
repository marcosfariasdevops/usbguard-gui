# Testing

The gate is `scripts/check/rust.sh`; run it on the whole workspace with `sh scripts/dev/box sh scripts/check/rust.sh`. CI runs it per part, each in its own image (see [CI](#ci)). Every tool runs with its full rule set and the tree holds zero findings.

| You are testing | Write | Where |
|---|---|---|
| Logic: parsing the tool's output or config, the model, decisions | A unit test (`#[cfg(test)] mod tests`) | next to the code in `crates/core` |
| Calling the tool (a command, D-Bus, a socket) | A test against a fake that behaves like the tool, behind a trait `core` owns | `crates/core` |
| What a frontend needs beside the logic: the threads, the clocks, which event a change gives ([ADR 0024](adr/0024-frontend-boundary-and-identity.md)) | A test that drives the `Session` against `usbguard_gui_core::connection::fake` (the fake daemon and Helper) with a channel for the UI thread; for the preset services and the first run, also a Helper store kept in memory and a temporary directory for the files | `crates/session/src/tests.rs`, `crates/session/src/services/tests.rs` |
| What the session shows through the desktop seam (status icon, notifications, screen lock, autostart, activation) and the settings | A test with the fake desktop (`crates/session/src/desktop/fake.rs`), which records what was shown and says what the desktop heard | `crates/session/src/tests/desktop.rs` |
| That the session's contract is complete without a toolkit: what a frontend does from start-up to Quit | A step in the headless frontend's scenario, against the session's fakes (its `fake` feature: the fake daemon and Helper, a store in memory, the fake desktop) | `crates/frontend-headless/tests/scenario.rs` |
| A bridge | Nothing beyond `core`'s and the session's tests while it only converts and forwards; if it holds logic, move the logic to `core` or the session | |
| The frontend boundary: no toolkit in the shared crates and the Helper, no D-Bus, thread, executor or user file in a frontend ([`docs/frontends.md`](frontends.md)) | `sh scripts/dev/box sh scripts/check/boundary.sh` (CI runs it); its own cases, a breach injected into a copy of the workspace, are in `scripts/check/scripts.sh` | `scripts/check/boundary.sh` |
| The UI | Run the app in the box and look; `qmllint` catches type and import errors | `crates/frontend-kde/qml` |
| The Flatpak's crate list, manifest and metainfo | `sh scripts/dev/box sh scripts/check/flatpak.sh` (CI runs it); `sh scripts/package/flatpak.sh --bundle` builds it offline | `scripts/check/flatpak.sh`, `packaging/flatpak/` |
| The packaging files (every frontend's desktop file and metainfo, the helper's units, polkit policy, D-Bus configuration) | `sh scripts/dev/box sh scripts/check/packaging.sh` (CI runs it); CI also builds and tries a frontend's Fedora packages when a pull request touches what they are made of (the build in the image `scripts/package/ci-image.sh <frontend>` builds, the try on the bare Fedora image) | `scripts/check/packaging.sh`, `packaging/`, `packaging/helper/` |
| The release and packaging scripts (version check, `tag.sh` promotion and `origin/master` check, `newest.sh`, `metainfo.sh`, `checksums.sh`, `sbom.sh`, the `rust-version` match, pinned images, `extract.sh`) | A case in `scripts/check/scripts.sh`, which runs them in a throwaway git repository: `sh scripts/dev/box sh scripts/check/scripts.sh` (CI runs it) | `scripts/check/scripts.sh` |
| The words the user reads: a message, its context, placeholders and plural forms | A sample of the new variant in its area's `samples()` (`crates/core/src/text/message`), which `every_context_names_a_role` holds to the rules; the catalog reader is tested against `.mo` files the tests build in two languages; `sh scripts/dev/box sh scripts/check/i18n.sh` (CI runs it) for the template, the translations and the QML, which holds no words; on screen: `sh scripts/dev/box sh scripts/i18n/pseudo.sh` and run the app with `LANGUAGE=qps` | `crates/core/src/text/` |
| A parser of untrusted text (the rule, preset, store, journal and helper-config parsers) | A property test in `crates/core/tests/parser_props.rs` (never panics on arbitrary text and on text built from the grammar's tokens; what a printer prints reads back); a cargo-fuzz target in `fuzz/fuzz_targets` with seeds in `fuzz/corpus` | `crates/core/tests/`, `fuzz/` |
| The crates' advisories, licences and sources | `sh scripts/dev/box cargo deny --locked check` (CI runs it; the rules are in `deny.toml`) | `deny.toml` |
| A package's runtime dependencies, and which package owns which file | `sh scripts/package/smoke.sh <target> [arch] [frontend]` after `run.sh` (on the host): installs the frontend's package with `usbguard-gui-helper` and `usbguard-gui-common` in a fresh container, checks that the Helper's files are the helper package's alone and the catalog the common one's, and starts the app | `scripts/package/deps.sh`, `scripts/package/try.sh`, `packaging/package.env` |

## CI
The CI images are the stages of `.forgejo/ci.Containerfile` ([ADR 0024](adr/0024-frontend-boundary-and-identity.md)), built on the runner's host by `scripts/ci/image.sh` under one number, which every workflow names:

| Image | What | Job in `.forgejo/workflows/ci.yml` |
|---|---|---|
| `localhost/usbguard-gui-ci-base` | No Qt and no GTK: Rust, gettext, the linters, coverage, cargo deny, the Flatpak and packaging validators | `check`: the commits, secrets, lint and docs checks, `rust.sh shared` (core, the session, the Helper, the headless frontend), coverage, the boundary, packaging, Flatpak, i18n and scripts checks, cargo deny. A shared crate that starts to need a toolkit fails to build here |
| `localhost/usbguard-gui-ci-kde` | The base with Qt and Kirigami | `kde`: `rust.sh kde` (the KDE frontend's clippy, tests, rustdoc, qmlformat and qmllint) |
| `localhost/usbguard-gui-ci` | The last stage, built from every frontend's: the dev box (`scripts/dev/box`) | none: it runs everything, so what passes in the box passes in every job |

A frontend's job and its `package-build` and `package-try` entries run on a pull request only when it touches that frontend (`scripts/ci/changes.sh`: its checks unless only another frontend's crate changed, its packages when a file they are made of changed), so a change to one frontend does not build another's packages; the jobs still report, so their checks can be required. A push to `dev` or `master` runs every job. `.github/workflows/ci.yml` runs the same `check` and frontend jobs on GitHub, building the same stages; a change to a gate step goes in both files. The release (`.forgejo/workflows/release.yml`) checks the tagged commit the same way, then builds, tries and publishes the packages per target and frontend (`scripts/release/assets.sh` publishes the shared packages once).

## Coverage
`scripts/check/coverage.sh` (CI runs it after `rust.sh`, skipped while the pull request is `WIP:`) measures the line coverage of `crates/core` with cargo-llvm-cov and fails below a floor, 85% (87.4% when it was set). The frontends are bridges and `helper` is thin, so none counts. Run it with `sh scripts/dev/box sh scripts/check/coverage.sh`; the per-file table shows where the lines are untested. Raise the floor when coverage grows; a change that lowers it needs the tests that bring it back.

No mocking libraries: write a fake that behaves like the real thing.

A fake on a socket pair serves its interfaces as its connection is built (`serve_at` on the builder, as `crates/core/src/desktop/tests/fake.rs` does): served afterwards, a call that comes first is dropped and the test waits for its answer forever. A test that waits for a signal bounds the wait (`within` there), so a signal that never comes fails the test instead of hanging the run.

## Fuzzing
`sh scripts/fuzz/run.sh [seconds per target] [target ...]` runs the cargo-fuzz targets from the seeds in `fuzz/corpus` (in the box: `sh scripts/dev/box sh scripts/fuzz/run.sh 60`). cargo-fuzz needs a nightly toolchain, so the script installs rustup, the nightly and cargo-fuzz under `FUZZ_HOME` (`/ci-cache/fuzz` in CI) the first time. The `fuzz` job in `.forgejo/workflows/ci.yml` runs it on the schedule only, two minutes per target; GitHub does not run it. `fuzz/` is outside the workspace, so `cargo deny` and the Flatpak crate list do not read it. A crash leaves its input in `fuzz/artifacts/<target>/`: turn it into a regression test in `crates/core`, fix the parser, and add a small seed if it helps.

## Hunting a bug
1. Reproduce it in a failing test in `crates/core`.
2. Fix the code until it passes, and keep the test.
