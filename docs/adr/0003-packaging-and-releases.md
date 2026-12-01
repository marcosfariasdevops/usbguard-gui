# 0003: Native packages per distro, a Flatpak, and releases from tags

Status: accepted, 2026-12-01.

## Context
The app ships to Linux desktops: Fedora, Debian and Ubuntu, and Arch, on x86_64 and on ARM and RISC-V boards, plus anyone who prefers a Flatpak. Each distro has its own package format and its own names for the same Qt and Kirigami packages, and a QML module the app imports is a runtime dependency that linking does not reveal.

## Decision
- One build per distro and architecture, in a container of that distro (`scripts/package/run.sh`, image list in `scripts/package/image.sh`): the package links against that distro's own Qt and Kirigami. A foreign architecture runs under qemu-user-static.
- The steps in the container are the same locally and in CI: `build.sh` installs the build dependencies, `stage.sh` builds and lays the app out under `/usr`, `native.sh` wraps it as a .deb, .rpm or Arch package. Library dependencies come from the binary; the QML modules and the tool the GUI drives are listed in `scripts/package/deps.sh` and `packaging/package.env`.
- `scripts/package/try.sh` installs the package with the distro's installer and starts the app offscreen: an undeclared runtime dependency fails it. `smoke.sh` runs it in a fresh container; the release jobs run it after the build.
- Debian and Ubuntu builds take rustup's stable toolchain, since their rustc is older than CXX-Qt's dependencies need; Fedora and Arch use their own.
- A Flatpak on the KDE runtime (`packaging/flatpak/`); cargo fetches the crates with network access during the build.
- Versions come from tags: `scripts/release/tag.sh` tags `master` with the next version from the Conventional Commits headers, and the tag message holds the notes. A `v*` tag runs `.forgejo/workflows/release.yml`, which builds every package and attaches it to the Forgejo release (`scripts/release/upload.sh`). Cargo.toml stays at 0.0.0; the build passes `APP_VERSION`.

## Consequences
- A release needs no machine but the runner, and a package a user installs is the one the release job tested.
- Emulated builds (aarch64, riscv64) are slow; Fedora publishes no riscv64 image and the KDE Flatpak runtime has no riscv64 build.
- The Flatpak is not Flathub-ready: Flathub builds offline and would need a generated `cargo-sources.json`.

## Alternatives
- One static or bundled build for every distro (AppImage): Qt and Kirigami bundled, out of step with the desktop's theme and updates.
- Distro build services (OBS, Copr, PPA): each its own account and format, and builds that happen away from the runner.
