# scripts

Shell for what the build tool does not do: the dev box, checks, CI and git hooks. Every script runs from any directory (`sh scripts/<dir>/<name>.sh`); its header says what it takes.

<!-- standard:begin table -->
| Folder | What | Scripts |
| --- | --- | --- |
| `scripts/dev` | A dev machine | `setup.sh` (tea and its login, the hooks, the image and the toolbox), `box` (runs a command in the toolbox) |
| `scripts/check` | Checks CI runs | `commits.sh` and `commit-header.sh` (Conventional Commits), `lint.sh` (ShellCheck, actionlint, zizmor, hadolint, codespell over the repo's own files), `docs.sh` (links and paths in the docs), `adr-index.sh` (prints `docs/adr/README.md`), `rust.sh` (fmt, clippy, tests, rustdoc, qmlformat, qmllint) |
| `scripts/ci` | The CI runner's host | `image.sh` (builds the image the CI job and the toolbox share) |
| `scripts/hooks` | Git hooks (`core.hooksPath`) | `commit-msg`, `pre-commit` |
<!-- standard:end table -->

Translations ([ADR 0026](../docs/adr/0026-user-facing-text-in-core.md)):

| Folder | What | Scripts |
| --- | --- | --- |
| `scripts/i18n` | Translatable strings | `extract.sh` (the Rust messages into the one `po/usbguard-gui.pot`, merged into each `po/<lang>.po`), `pseudo.sh` (a pseudo-translation of the template, never shipped, to see on screen which text comes from the catalog) |
| `scripts/check` | A check CI runs | `i18n.sh` (fails on a translation call or words in the QML, a frontend's own message not on the allowlist in `docs/frontends.md`, a stale template, a Rust message without a context or with a glossary term spelled otherwise, a translation that changed a message's placeholders or lost its mnemonic, and a sentence in the Rust outside the text module) |

Packaging and releases ([ADR 0003](../docs/adr/0003-packaging-and-releases.md)):

| Folder | What | Scripts |
| --- | --- | --- |
| `scripts/package` | Packages | `run.sh <target> [arch]` (a native package in a podman container of that distro, into `dist/`), `smoke.sh <target> [arch]` (installs it in a fresh one and starts the app), `flatpak.sh` (the Flatpak); inside the container: `build.sh`, `stage.sh`, `native.sh`, `try.sh`; helpers: `ci-image.sh` (builds the image CI's package-build job runs in, from `.forgejo/package-build.Containerfile`; run it on the runner's host after a change to that file or to `deps.sh`, with the tag bumped in `ci.yml`; the image must exist on the runner host before the job runs, so run it there before merging a tag bump), `image.sh` (the distro images, pinned by digest), `family.sh`, `deps.sh`, `newest.sh` (the highest version among package files), `metainfo.sh`, `cargo-sources.sh` (the Flatpak's crate list from Cargo.lock), `screenshots.sh` (the metainfo's screenshots, in the box) |
| `scripts/release` | Releases | `tag.sh` (tags the next version on `master`, or promotes the newest pre-release), `version.sh` (the version a build carries, which it validates), `upload.sh` (attaches files to the Forgejo release) |
| `scripts/check` | A check CI runs | `scripts.sh` (tests of the release and packaging scripts: version check, `tag.sh` in a throwaway repository, `newest.sh`, `metainfo.sh`, pinned images, `extract.sh`, `pseudo.sh`, and `boundary.sh` on copies of the workspace with a breach injected) |

The frontend boundary ([ADR 0024](../docs/adr/0024-frontend-boundary-and-identity.md), [`docs/frontends.md`](../docs/frontends.md)):

| Folder | What | Scripts |
| --- | --- | --- |
| `scripts/check` | A check CI runs | `boundary.sh` (no toolkit crate in the dependency tree of core, the session, the Helper and the headless frontend; the Helper on core alone with no catalog reader; no zbus or futures crate among a frontend's dependencies, and no D-Bus call, daemon client, thread, executor or user file in its sources) |
