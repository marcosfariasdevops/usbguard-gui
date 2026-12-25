# 0040: A shorter release: fewer jobs, and the second build beside the first

Status: accepted, 2026-12-25. Amends [ADR 0031](0031-reproducible-package-builds.md) (which packages the release builds a second time, and when) and [ADR 0034](0034-releases-build-on-github.md) (`try` is a step of the build job).

## Context
The release of `v0.1.0-alpha.8` took 37 minutes. Each target was built, then built again and tried in two more jobs that waited for the first, on an account that runs 20 jobs at a time. A `try` job ran for under a minute and waited up to 16 for a runner. A KDE rebuild took 6 minutes, and nothing it found could fail the release but the shared packages, which the GNOME rebuild makes too: a KDE program differs from build to build until cxx-qt links Qt's modules in a fixed order (ADR 0031).

## Decision
- **The second build runs beside the first.** `reproduce` needs only the gate, since it reads nothing from the first build, and a `compare` job judges the two, as in kanata-gui.
- **The second build is the GNOME part's alone.** It makes the shared `usbguard-gui-helper` and `usbguard-gui-common`, which `compare.sh` holds byte for byte. The release publishes the GNOME jobs' ones, the ones built twice: the publish job names the GNOME targets first, and `scripts/release/assets.sh` takes a file from the first target that has it.
- **`try` is a step of the build job**, in a fresh container of the bare distro image as before.
- **cxx-qt-lib and cxx-qt-lib-extras are built at `opt-level = 1`** in the release profile. Their C++ registers types and wraps Qt's calls one by one, and one of its files held the build for 28 s alone at `-O3`.
- **dnf is bounded in time** (`scripts/package/dnf.sh`: five minutes, three tries). A Fedora job of kanata-gui stood silent at an install for 15 minutes.
- **The assets are uploaded eight at a time** (`scripts/release/github.sh`).

## Consequences
- Fifteen builds start together after the gate and nothing else is built after them, so none waits for a runner when nothing else runs.
- The release no longer prints how two builds of a KDE package differ. `scripts/package/repro.sh <target> x86_64 kde` does, on a host. The first cxx-qt release with cxx-qt#1506 puts the KDE entries back into `reproduce` and `compare`, as a check that fails.
- A try that fails fails its build job, whose packages are then not uploaded.
