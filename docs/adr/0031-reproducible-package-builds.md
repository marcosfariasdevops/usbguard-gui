# 0031: Package builds are reproducible, and the release proves it

Status: accepted, 2026-12-03. Amends [ADR 0003](0003-packaging-and-releases.md): how the packages are built, and what a release builds, checks and publishes. Fills #212. Amended by [ADR 0040](0040-shorter-release.md): the release builds the GNOME part a second time, beside the first build, not the KDE one.

## Context
Fedora asks the packages it builds to be reproducible (the "Reproducible Package Builds" change of Fedora 43), and Debian and Arch test their archives the same way. A package that two builds of one commit make byte for byte alike lets anyone check that the file on the release is what the commit builds. [ADR 0003](0003-packaging-and-releases.md) pins the base images by digest and the deb toolchain by `RUST_TOOLCHAIN`, but nothing fixed what a build stamps into a package.

Measured on 2026-12-03: the packages of one commit, built twice for fedora-45 and debian-13 (x86_64, KDE frontend) from the pinned images, the second time from an empty cache with the source at another path (`scripts/package/repro.sh`, diffoscope for the differences). Every package differed:

| Cause | Where |
|---|---|
| The files' modification times, the build time of the build, in the packages | .deb (every member and file), .rpm (headers and payload), Arch package (`.MTREE`, the archive) |
| The `.rpm` header checksums that follow from those times | .rpm |
| The directory and the PKGBUILD's checksum in `.BUILDINFO` (`mktemp`'s random directory, which the PKGBUILD names) | Arch package |
| The version, from the newest tag, when a tag arrived between two builds of one checkout | all (a flaw of the measurement, fixed by building from one clone) |
| The order of the bridge's C++ objects in the library, from a hash of their directory (the `cc` crate), which moves the Qt symbols and PLT entries of the KDE binary | the KDE package's binary |
| The resources' modification times that `rcc` embeds (cxx-qt runs it with an empty environment, so it does not see `SOURCE_DATE_EPOCH`) | the KDE package's binary |
| The order of Qt's libraries on the link line: cxx-qt-build 0.10.0 keeps the Qt modules in a `HashSet`, whose order changes with every process (fixed upstream in [cxx-qt#1506](https://github.com/KDAB/cxx-qt/pull/1506), not in a release yet) | the KDE package's binary |

The Helper and the catalog (pure Rust and data) came out the same once the times were clamped, whatever the source path.

## Decision
- **One date.** `SOURCE_DATE_EPOCH` is the one in the environment or the commit date of `HEAD` (`scripts/package/epoch.sh`). `build.sh` exports it after git is installed; cargo, `dpkg-deb` and `makepkg` read it; Qt's `rcc` reads it too, but cxx-qt runs it with an empty environment, so `stage.sh` points cxx-qt (`QMAKE`) at a qmake whose `rcc` sets it first; `native.sh` sets the modification time of the staged files to it, gives `rpmbuild` the macros that take the build time and the files' mtimes from it and a fixed build host, and `metainfo.sh` dates a development build's release by it.
- **One path.** `stage.sh` builds from a copy of the tracked and new files at `/usr/src/usbguard-gui`, not from where the checkout is, reaches cargo's target directory, where cxx-qt generates the bridge's C++, by the fixed link `/usr/src/target`, and remaps the cargo and rustup homes in `RUSTFLAGS` and in the C and C++ compiler's flags. `native.sh` runs `makepkg` in a directory of a fixed name.
- **The record.** Each build writes `usbguard-gui-<frontend>-<version>-<distro>-<arch>.buildinfo` (`scripts/package/buildinfo.sh`): the commit, `SOURCE_DATE_EPOCH`, the toolchain and every installed package with its version, sorted. It is published with the packages (`assets.sh` takes it by its version, `SHA256SUMS` covers it). Fedora and Arch install the day's packages, so a rebuild later starts from the versions this file lists.
- **The check.** `scripts/package/repro.sh` builds twice apart and compares (docs/testing.md). The release's `reproduce` job, one per target after `build`, builds the tagged commit again from a clone at another path with its own cargo home, rustup home and target directory, and `scripts/package/compare.sh` compares it with the `build` job's packages; `publish` needs it, so nothing is published while a shared package (`usbguard-gui-helper`, `usbguard-gui-common`) differs. A frontend's package is compared and its difference printed, but does not fail the job while it links through cxx-qt-build 0.10.0 (the link order above); the first cxx-qt release with cxx-qt#1506 makes it a failure again. `compare.sh` leaves the `.buildinfo` files out and prints their difference after a failure.

## Consequences
- Until a cxx-qt-build release carries cxx-qt#1506, the release proves the Helper and the catalog, not the KDE binary.
- A release builds every x86_64 target twice from empty caches in the second job, so it takes about as long again.
- The two jobs install the day's packages on Fedora and Arch. A repository that moves between them fails the check; the `.buildinfo` difference says so, and the job runs again.
- The release workflow (`.github/workflows/release.yml`, [ADR 0034](0034-releases-build-on-github.md)) is the only place the check blocks; the aarch64 and riscv64 packages, built by hand, are not checked.
- The Flatpak bundle is not covered: its ostree commit carries a time, and flatpak-builder was not measured.
- The build's sources are a copy: a build reads only what git lists (tracked and untracked, not ignored) and not `third_party/`.

## Alternatives
- Build from the checkout and only normalize the result (`strip-nondeterminism`, `add-determinism`): it fixes the times but not the order of the objects in the binary, which comes from a path.
- `-ffile-prefix-map` or `--remap-path-prefix` for the checkout: neither changes the hash `cc` takes of a source's path.
- Compare only in a scheduled CI job: a release would then publish what has not been compared.
