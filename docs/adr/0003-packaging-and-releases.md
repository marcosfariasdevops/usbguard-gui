# 0003: Native packages per distro, a Flatpak, and releases from tags

Status: accepted, 2026-12-01.

## Context
The app ships to Linux desktops: Fedora, Debian and Ubuntu, and Arch, on x86_64 and on ARM and RISC-V boards, plus anyone who prefers a Flatpak. Each distro has its own package format and its own names for the same Qt and Kirigami packages, and a QML module the app imports is a runtime dependency that linking does not reveal.

## Decision
- One build per distro and architecture, in a container of that distro (`scripts/package/run.sh`, image list in `scripts/package/image.sh`): the package links against that distro's own Qt and Kirigami. A foreign architecture runs under qemu-user-static.
- The steps in the container are the same locally and in CI: `build.sh` installs the build dependencies, `stage.sh` builds and lays the app out under `/usr`, `native.sh` wraps it as a .deb, .rpm or Arch package. Library dependencies come from the binary; the QML modules and the tool the GUI drives are listed in `scripts/package/deps.sh` and `packaging/package.env`.
- `scripts/package/try.sh` installs the package with the distro's installer and starts the app offscreen: an undeclared runtime dependency fails it. `smoke.sh` runs it in a fresh container, and so do the release and CI jobs: a build job writes the package to the runner's cache volume, and a separate try job starts from the bare distro image, where `build.sh` never installed the build dependencies. The release uploads only after every try passed.
- The gate runs on pull requests and again on pushes to `dev` and `master`; the release workflow runs fmt, clippy, the tests, qmllint, the i18n and Flatpak checks on the tagged commit before it builds anything. A pull request that touches the packaging (`scripts/package/`, `packaging/`, `Cargo.lock`, the QML, the helper, the workflows) builds and tries the Fedora package with the same scripts; `scripts/check/packaging.sh` validates the desktop file and the helper's unit, polkit policy and D-Bus configuration on every run.
- The release token reaches `upload.sh` and git through the environment (`RELEASE_TOKEN`, `GIT_CONFIG_*`), never as an argument, and curl reads its header from a private file.
- Debian and Ubuntu builds take rustup's stable toolchain, since their rustc is older than CXX-Qt's dependencies need; Fedora and Arch use their own.
- A Flatpak on the KDE runtime (`packaging/flatpak/`) that builds without network, as Flathub requires: `packaging/flatpak/cargo-sources.json` lists every crate of `Cargo.lock` as a source flatpak-builder downloads first, and cargo builds with `--offline` from them. `scripts/package/cargo-sources.sh` writes the file with flatpak-cargo-generator (pinned to a flatpak-builder-tools commit in `.forgejo/ci.Containerfile`, with flatpak-builder and flatpak-builder-lint); CI runs it with `--check` and fails while the file is not what `Cargo.lock` yields.
- The AppStream metainfo is a template: `scripts/package/metainfo.sh` fills in the URLs of `packaging/package.env` and a `<release>` per tag, its description the notes of the tag message. The screenshots are PNGs in `packaging/screenshots/`; their `<image>` URLs are `SCREENSHOT_BASE_URL` (`PUBLIC_URL/screenshots`) plus the file name, since the forge is local and Flathub fetches them from the web. `PUBLIC_URL` in `packaging/package.env` is the one place to change when the public mirror exists; the PNGs get published there.
- `scripts/check/flatpak.sh` (a CI step) needs no build but does need outbound access to Flathub (`flatpak-builder-lint manifest` fetches its summary, and crashes without network; the CI runner has it): the crate list is current, the manifest passes that lint and the metainfo validates without fetching its URLs. After a build, `flatpak-builder-lint builddir build/flatpak-app` checks the result; `flatpak-builder-lint appstream` also fetches the URLs, so it passes only once `PUBLIC_URL` serves them. `scripts/package/screenshots.sh` retakes the screenshots in the dev box from the app against a fake daemon (`scripts/package/fake-usbguard.py`).
- Versions come from tags: `scripts/release/tag.sh` tags `master` with the next version from the Conventional Commits headers, and the tag message holds the notes. A `v*` tag runs `.forgejo/workflows/release.yml`, which builds every package and attaches it to the Forgejo release (`scripts/release/upload.sh`). Cargo.toml stays at 0.0.0; the build passes `APP_VERSION`.

## Consequences
- A release needs no machine but the runner, and a package a user installs is the one the release job tested.
- Emulated builds (aarch64, riscv64) are slow; Fedora publishes no riscv64 image and the KDE Flatpak runtime has no riscv64 build.
- The Flatpak builds offline. A Flathub submission still needs the manifest in its own repository with the app's source as a `git` source at a release tag instead of the local `dir`, and `PUBLIC_URL` pointing at a public place that serves the screenshots.

## Alternatives
- One static or bundled build for every distro (AppImage): Qt and Kirigami bundled, out of step with the desktop's theme and updates.
- Distro build services (OBS, Copr, PPA): each its own account and format, and builds that happen away from the runner.
