# scripts

Shell for what the build tool does not do: the dev box, checks, CI and git hooks. Every script runs from any directory (`sh scripts/<dir>/<name>.sh`); its header says what it takes.

| Folder | What | Scripts |
| --- | --- | --- |
| `scripts/dev` | A dev machine | `setup.sh` (checks gh, the hooks, the image and the toolbox), `box` (runs a command in the toolbox) |
| `scripts/check` | Checks CI runs | `commits.sh` and `commit-header.sh` (Conventional Commits), `lint.sh` (ShellCheck, actionlint, zizmor, hadolint, codespell over the repo's own files), `docs.sh` (links and paths in the docs), `reuse.sh` (REUSE licence compliance), `adr-index.sh` (prints `docs/adr/README.md`), `rust.sh` (fmt, clippy, tests, rustdoc, qmlformat, qmllint) |
| `scripts/check` | A check CI runs | `blueprint.sh` (the GNOME frontend's UI lint: `blueprint-compiler format` and a compile of every `.blp` file) |
| `scripts/ci` | CI and the box | `image.sh` (builds the toolbox's image, the last stage of `.github/ci.Containerfile`, tagged with the file's hash), `changes.sh` (whether a pull request concerns a frontend's job) |
| `scripts/hooks` | Git hooks (`core.hooksPath`) | `commit-msg`, `pre-commit` |

Translations ([ADR 0026](../docs/adr/0026-user-facing-text-in-core.md)):

| Folder | What | Scripts |
| --- | --- | --- |
| `scripts/i18n` | Translatable strings | `extract.sh` (the Rust messages into the one `po/usbguard-gui.pot`, merged into each `po/<lang>.po`), `pseudo.sh` (a pseudo-translation of the template, never shipped, to see on screen which text comes from the catalog) |
| `scripts/check` | A check CI runs | `i18n.sh` (fails on a translation call or words in the QML or in the GNOME frontend's Blueprint files, a frontend's own message not on the allowlist in `docs/frontends.md`, a stale template, a Rust message without a context or with a glossary term spelled otherwise, a translation that changed a message's placeholders or lost its mnemonic, and a sentence in the Rust outside the text module) |

Packaging and releases ([ADR 0003](../docs/adr/0003-packaging-and-releases.md)):

| Folder | What | Scripts |
| --- | --- | --- |
| `scripts/package` | Packages | `run.sh <target> [arch] [frontend]` (in a podman container of that distro, into `dist/`: the frontend's package, default `kde`, and the shared `usbguard-gui-helper` and `usbguard-gui-common`), `repro.sh <target> [arch] [frontend]` (builds a clone of `HEAD` twice apart and compares the packages, `compare.sh`; docs/testing.md, Reproducible builds), `smoke.sh <target> [arch] [frontend]` (installs the three in a fresh one, checks which package owns the shared files and starts the app), `flatpak.sh [--no-run\|--bundle] [frontend]` (a frontend's Flatpak); inside the container: `build.sh`, `stage.sh` (one root per package), `native.sh` (a package per root), `try.sh`; helpers: `scripts/frontends.sh` (the frontends, read from `.standard.toml`; with `--packaged`, the ones `PACKAGED_FRONTENDS` in `packaging/package.env` names), `frontend.sh` (sourced: a frontend's package, app id and summary from `packaging/package.env`, and `FRONTENDS`), `catalog.sh` (compiles `po/*.po` for the common package and each Flatpak), `desktop.sh [frontend]` (a frontend's desktop file with its actions named in the catalog's languages), `ci-image.sh [frontend]` (builds the images a frontend's package job runs in, together, from `.github/package-build.Containerfile` and `.github/package-try.Containerfile`; CI builds them on every run), `image.sh` (the distro images, pinned by digest), `family.sh`, `deps.sh`, `newest.sh` (the highest version among package files), `epoch.sh` (`SOURCE_DATE_EPOCH`: the commit date), `buildinfo.sh` (the build's record of its toolchain and installed packages, published with the packages), `compare.sh` (two directories of packages, byte for byte), `metainfo.sh`, `cargo-sources.sh` (the Flatpak's crate list from Cargo.lock), `screenshots.sh` (the metainfo's screenshots, in the box) |
| `scripts/release` | Releases | `tag.sh` (tags the next version on `master`, or promotes the newest pre-release), `from-github.sh` (the steps of `.github/workflows/tag-release.yml`, which tags once the owner approved; `from-github.test.sh` tests it), `version.sh` (the version a build carries, which it validates), `github.sh` (attaches files to the GitHub release), `checksums.sh` (`SHA256SUMS`, signed when there is a key), `assets.sh` (the files of a release, per target and frontend, the shared packages once), `sbom.sh` (an SBOM per frontend and the helper) |
| `scripts/check` | A check CI runs | `scripts.sh` (tests of the release and packaging scripts: version check, `tag.sh` in a throwaway repository, `newest.sh`, `metainfo.sh`, pinned images, `extract.sh`, `pseudo.sh`, and `boundary.sh` on copies of the workspace with a breach injected) |

The frontend boundary ([ADR 0024](../docs/adr/0024-frontend-boundary-and-identity.md), [`docs/frontends.md`](../docs/frontends.md)):

| Folder | What | Scripts |
| --- | --- | --- |
| `scripts/check` | A check CI runs | `boundary.sh` (no toolkit crate in the dependency tree of core, the session, the Helper and the headless frontend; the Helper on core alone with no catalog reader; no zbus or futures crate among a frontend's dependencies, and no D-Bus call, daemon client, thread, executor or user file in its sources; no command of the session's that a frontend calls and the headless scenario does not) |
