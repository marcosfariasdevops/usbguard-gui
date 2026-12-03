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

My main workflow runs on a private forge, and this GitHub repository is its mirror. It is still the place to take part: open issues and pull requests here as usual; [CONTRIBUTING.md](CONTRIBUTING.md) explains how a pull request gets merged.

</details>

A KDE app for [USBGuard](https://usbguard.github.io/): see the USB devices plugged into the computer, allow or block each one, and edit the rules that decide what happens to the next one. It drives the USBGuard daemon you already run and never edits its files behind its back.

> [!NOTE]
> This is a graphical interface for [USBGuard](https://github.com/USBGuard/usbguard), the official project that ships the daemon and its command-line tool. Report problems with the daemon itself there, and problems with this app [here](https://github.com/marcosfariasdevops/usbguard-gui/issues).

![The Devices page: every USB device, with its state and what you can do with it](packaging/screenshots/devices.png)

## Features

- **Every device at a glance**: what it is, where it is plugged in, whether it is allowed or blocked. **Allow** it for now, **Allow always** with a rule, or **Block** it now and next time.
- **Protection states**: **Protected** (the policy decides, unknown devices are blocked), **Locked** (every new device is blocked) and **Paused** (unknown devices are let in for a set time, then protection turns back on by itself).
- **A rule editor**: the policy as a list, rules per port, and the raw rule text when you want it, with a guard that warns before a change would lock out your keyboard.
- **Presets**: named sets of rules such as "Home dock" or "Travel", applied with one password prompt, imported and exported.
- **A port map**: the computer's USB ports by place, with names and sides you can correct.
- **A first-run policy** built from the devices connected now, so turning USBGuard on does not lock you out.
- **Tray icon and notifications**: the state in the panel, and a notification when a device is blocked.

![The Rules page: the rules that decide what happens to the next device](packaging/screenshots/rules.png)

## Requirements

- Linux with Qt 6 and Kirigami; made for KDE Plasma.
- [USBGuard](https://usbguard.github.io/) 1.1.2 or later, with its D-Bus service running:

  ```sh
  sudo systemctl enable --now usbguard usbguard-dbus
  ```

> [!NOTE]
> Fedora ships the D-Bus service as its own package, `usbguard-dbus`; Debian, Ubuntu and Arch include it in `usbguard`. The app's packages pull in what they need.

## Installation

Download the three packages for your distro from the [latest release](https://github.com/marcosfariasdevops/usbguard-gui/releases/latest): the app, `usbguard-gui-kde`, and the two it shares with any other frontend, `usbguard-gui-helper` (the root helper) and `usbguard-gui-common` (the translations). Install them together with the package manager:

```sh
sudo dnf install ./usbguard-gui-{kde,helper,common}-*.rpm        # Fedora
sudo apt install ./usbguard-gui-{kde,helper,common}_*.deb        # Debian, Ubuntu
sudo pacman -U ./usbguard-gui-{kde,helper,common}-*.pkg.tar.zst  # Arch
```

Coming from 0.1.0-alpha.1, which was one package named `usbguard-gui`: remove it first (`sudo dnf remove usbguard-gui`, `sudo apt remove usbguard-gui`, `sudo pacman -R usbguard-gui`). The new packages conflict with it, and settings, presets and port corrections from that version are not carried over.

Every release also lists `SHA256SUMS` (the packages, the Flatpak bundle and the SBOMs). Check what you downloaded with `sha256sum -c --ignore-missing SHA256SUMS` in the folder that holds it. When the release has `SHA256SUMS.sig` it is signed with [minisign](https://jedisct1.github.io/minisign/): `minisign -Vm SHA256SUMS -x SHA256SUMS.sig -p minisign.pub`, the key being the one in the repository's packaging/release/minisign.pub, which the release also attaches as `minisign.pub` beside the signature. A release without the signature file was published unsigned. On GitHub a pre-release `.deb` or `.rpm` has its `~` stored as a dot, so rename it back before the check. The SBOMs (`*.cdx.json`, CycloneDX) list the crates each program is built from.

Packages are built for x86_64, with aarch64 and riscv64 on request. A Flatpak builds from `packaging/flatpak/`; it still needs USBGuard installed on the host ([what the sandbox can reach](docs/adr/0005-flatpak-sandbox.md)).

## How it works

- The app talks to `usbguard-daemon` over D-Bus (`org.usbguard1`, served by `usbguard-dbus`). It never runs as root.
- Every change to the policy, and Paused, asks for your password through polkit, and nothing is cached ([ADR 0004](docs/adr/0004-usbguard-over-dbus.md)).
- A small root helper, `usbguard-gui-helper`, started on demand, turns protection back on, keeps Paused and ends it at its deadline whether or not the app runs, keeps the saved presets and the active preset, and applies a whole rule change behind a single prompt. Without a password it can only tighten ([ADR 0007](docs/adr/0007-protect-helper.md), [ADR 0025](docs/adr/0025-helper-keeps-paused-and-the-active-preset.md)).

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
