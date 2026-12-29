<div align="center">

<img src="packaging/dev.marcosfarias.UsbguardGui.Kde.svg" alt="" width="96" height="96">

# USBGuard GUI

**Review, allow and block USB devices on KDE Plasma**

[![License: GPL v3 or later](https://img.shields.io/badge/license-GPL--3.0--or--later-blue.svg)](LICENSE)
![Rust](https://img.shields.io/badge/Rust-2024-orange.svg)
![Qt 6 + Kirigami](https://img.shields.io/badge/Qt_6-Kirigami-41cd52.svg)

[Website](https://marcosfarias.dev/projects/usbguard-gui) · [Releases](https://github.com/marcosfariasdevops/usbguard-gui/releases/latest) · [Issues](https://github.com/marcosfariasdevops/usbguard-gui/issues) · [USBGuard](https://github.com/USBGuard/usbguard)

</div>

<details>
<summary>A note from the author</summary>

I'm a computer science student, and this project was built largely with the help of AI. That is not an excuse for shortcuts: it tries to follow good engineering practice (decisions recorded as [ADRs](docs/adr/README.md), tests for the logic, every check held at zero findings) and to put what I study in computer science to work.

All the work happens here on GitHub: issues, milestones, pull requests and CI. Open issues and pull requests as usual; [CONTRIBUTING.md](CONTRIBUTING.md) explains how a pull request gets merged.

</details>

A KDE app for [USBGuard](https://usbguard.github.io/): see the USB devices plugged into the computer, allow or block each one, and edit the rules that decide what happens to the next one. It drives the USBGuard daemon you already run and never edits its files behind its back.

> [!NOTE]
> This is a graphical interface for [USBGuard](https://github.com/USBGuard/usbguard), the official project that ships the daemon and its command-line tool. Report problems with the daemon itself there, and problems with this app [here](https://github.com/marcosfariasdevops/usbguard-gui/issues).

![The Devices page: every USB device, with its state and what you can do with it](packaging/screenshots/devices.png)

## Features

- **Every device at a glance**: what it is, where it is plugged in, whether it is allowed or blocked. **Allow** it for now, **Allow always** with a rule, or **Block** it now and next time.
- **Protection states**: **Protected** (the policy decides, unknown devices are blocked), **Locked** (every new device is blocked) and **Paused** (unknown devices are let in for a set time or until logout, while rules that match a device still apply).
- **A rule editor**: the policy as a list, rules per port, and the raw rule text when you want it, with a guard that warns before a change would lock out your keyboard.
- **Presets**: named sets of rules such as "Home dock" or "Travel", applied with one password prompt, imported and exported.
- **A port map**: the computer's USB ports by place, with names and sides you can correct.
- **A first-run policy** built from the devices connected now, so turning USBGuard on does not lock you out.
- **Tray icon and notifications**: the state in the panel, and a notification when a device is blocked.

![The Rules page: the rules that decide what happens to the next device](packaging/screenshots/rules.png)

## Requirements

- Linux, with KDE Plasma for the KDE frontend or GNOME for the GNOME frontend.
- [USBGuard](https://usbguard.github.io/) 1.1.2 or later, with its D-Bus service running:

  ```sh
  sudo systemctl enable --now usbguard usbguard-dbus
  ```

> [!NOTE]
> Fedora ships the D-Bus service as its own package, `usbguard-dbus`; Debian, Ubuntu and Arch include it in `usbguard`. The app's packages pull in what they need.

## Installation

Add the [package repository](https://marcosfariasdevops.github.io/linux-packages/) for Fedora, Debian, Ubuntu or Arch once, then install `usbguard-gui-kde` (KDE Plasma) or `usbguard-gui-gnome` (GNOME) with `dnf`, `apt` or `pacman`. The page has the commands for each distro. The package manager brings USBGuard and the shared packages, and updates come with the rest of the system. Then turn the daemon on as [Requirements](#requirements) says.

The sections below install by hand from a release instead. Each [release](https://github.com/marcosfariasdevops/usbguard-gui/releases) (all pre-releases for now, the newest on top) lists about thirty files. To install you need three of them, or one Flatpak bundle.

### 1. Pick a frontend

| Frontend | Made for | Its package |
|---|---|---|
| KDE | KDE Plasma (Qt 6, Kirigami) | `usbguard-gui-kde` |
| GNOME | GNOME (GTK 4, libadwaita) | `usbguard-gui-gnome` |

Both need the two packages every frontend shares: `usbguard-gui-helper` (the root helper) and `usbguard-gui-common` (the translations). The two frontends can be installed side by side.

### 2. Download the three packages for your distro

| Distro | The frontend's and the helper's file ends in | `usbguard-gui-common`'s ends in |
|---|---|---|
| Fedora 45 | `.fc45.x86_64.rpm` | `.fc45.noarch.rpm` |
| Debian 13 | `_debian13_amd64.deb` | `_debian13_all.deb` |
| Ubuntu 26.04 | `_ubuntu26.04_amd64.deb` | `_ubuntu26.04_all.deb` |
| Arch Linux | `-x86_64.pkg.tar.zst` | `-any.pkg.tar.zst` |

So for KDE on Fedora: `usbguard-gui-kde-…fc45.x86_64.rpm`, `usbguard-gui-helper-…fc45.x86_64.rpm` and `usbguard-gui-common-…fc45.noarch.rpm`. With the [GitHub CLI](https://cli.github.com/), into the current folder:

```sh
tag=$(gh release list -R marcosfariasdevops/usbguard-gui -L 1 --json tagName -q '.[0].tagName')
gh release download "$tag" -R marcosfariasdevops/usbguard-gui -p SHA256SUMS \
  -p 'usbguard-gui-kde*.fc45.*' -p 'usbguard-gui-helper*.fc45.*' -p 'usbguard-gui-common*.fc45.*'
```

Put `gnome` in place of `kde` for the GNOME frontend, and `_debian13_`, `_ubuntu26.04_` or `.pkg.tar.` in place of `.fc45.` for another distro.

### 3. Install them together

```sh
sudo dnf install ./usbguard-gui-{kde,helper,common}-*.fc45.*.rpm         # Fedora 45
sudo apt install ./usbguard-gui-{kde,helper,common}_*_debian13_*.deb     # Debian 13
sudo apt install ./usbguard-gui-{kde,helper,common}_*_ubuntu26.04_*.deb  # Ubuntu 26.04
sudo pacman -U ./usbguard-gui-{kde,helper,common}-*.pkg.tar.zst          # Arch Linux
```

(`gnome` in place of `kde` for the GNOME frontend.) The package manager pulls in USBGuard and the libraries from your distro's repositories. Turn the daemon on as [Requirements](#requirements) says, then start **USBGuard GUI** from the application menu.

To update, download the newer release's three packages and run the same command. To remove: `sudo dnf remove usbguard-gui-kde usbguard-gui-helper usbguard-gui-common` (`sudo apt remove …`, `sudo pacman -R …` with the same names).

Coming from 0.1.0-alpha.1, which was one package named `usbguard-gui`: remove it first (`sudo dnf remove usbguard-gui`, `sudo apt remove usbguard-gui`, `sudo pacman -R usbguard-gui`). The new packages conflict with it, and settings, presets and port corrections from that version are not carried over.

### Or the Flatpak bundle

```sh
flatpak install --user ./usbguard-gui-kde-*-x86_64.flatpak    # or usbguard-gui-gnome-…
```

The bundle fetches its runtime from Flathub, and offers to add Flathub when it is not set up. It does not hold USBGuard, which comes from your distro (`usbguard`, and on Fedora `usbguard-dbus` too), turned on as [Requirements](#requirements) says. Nor does it hold the root helper, which a Flatpak cannot install: without it Paused and Locked on screen lock are not offered, so install the native `usbguard-gui-helper` package beside the bundle to have them ([what the sandbox can reach](docs/adr/0005-flatpak-sandbox.md)). A bundle does not update itself: install the newer one the same way.

### Check what you downloaded

`SHA256SUMS` lists every file of the release. On GitHub a pre-release `.deb` or `.rpm` has the `~` of its version stored as a dot, so rename those back first, then check, in the folder that holds them:

```sh
for f in *.deb *.rpm; do g=$(printf %s "$f" | sed -E 's/\.(alpha|beta)\./~\1./'); [ "$f" = "$g" ] || mv "$f" "$g"; done
sha256sum -c --ignore-missing SHA256SUMS
```

Verify the signature of `SHA256SUMS` with [minisign](https://jedisct1.github.io/minisign/): `minisign -Vm SHA256SUMS -x SHA256SUMS.sig -p minisign.pub`, the key being the one in the repository's packaging/release/minisign.pub, which the release also attaches as `minisign.pub` beside the signature. Older releases without the signature file were published unsigned. The release workflow now requires a verified signature before publishing.

### The other files of a release

| File | What it is |
|---|---|
| `SHA256SUMS`, `SHA256SUMS.sig`, `minisign.pub` | The checksums of every file, and their signature when the release is signed. |
| `*.cdx.json` | SBOMs (CycloneDX): the crates each program is built from. |
| `*.buildinfo` | What each package was built with, to build it again bit for bit ([reproducible builds](docs/adr/0031-reproducible-package-builds.md)). |

None of them is needed to install. Packages are built for x86_64; aarch64 and riscv64 builds are made on request, so [open an issue](https://github.com/marcosfariasdevops/usbguard-gui/issues) if you need one. A Flatpak also builds from `packaging/flatpak/` (`sh scripts/package/flatpak.sh`).

## How it works

- The app talks to `usbguard-daemon` over D-Bus (`org.usbguard1`, served by `usbguard-dbus`). It never runs as root.
- Every change to the policy, and Paused, asks for your password through polkit, and nothing is cached ([ADR 0004](docs/adr/0004-usbguard-over-dbus.md)).
- A small root helper, `usbguard-gui-helper`, started on demand, turns protection back on, keeps Paused and ends it at its deadline or at logout whether or not the app runs, keeps the saved presets and the active preset, and applies a whole rule change behind a single prompt. Without a password it can only tighten ([ADR 0007](docs/adr/0007-protect-helper.md), [ADR 0025](docs/adr/0025-helper-keeps-paused-and-the-active-preset.md)).

> [!IMPORTANT]
> USBGuard decides; the app is its interface. Close the app and the daemon keeps protecting the computer with the same policy.

## Building from source

Every build, test and check runs in a toolbox made from the CI job's image, so the host needs only podman and toolbox:

```sh
sh scripts/dev/setup.sh                       # once: the image, its toolbox and the git hooks
sh scripts/dev/box cargo run -p usbguard-gui-kde  # run the app
sh scripts/dev/box sh scripts/check/rust.sh   # the checks CI runs
sh scripts/package/run.sh fedora-45           # a native package into dist/ (also debian-13, ubuntu-26.04, arch)
```

The code is a Cargo workspace: `crates/core` holds the logic and its tests with no Qt, `crates/session` the session a frontend starts once (its threads, clocks and typed events, [ADR 0024](docs/adr/0024-frontend-boundary-and-identity.md)), `crates/frontend-kde` the KDE frontend (the CXX-Qt bridges and the QML), `crates/helper` the root helper ([the stack](docs/adr/0002-stack.md)). [`CONTRIBUTING.md`](CONTRIBUTING.md) says how to send a change, [`SECURITY.md`](SECURITY.md) how to report a vulnerability, [`AGENTS.md`](AGENTS.md) describes the workflow and [`docs/testing.md`](docs/testing.md) what to test and where.
