# 0010: Find the USB ports in sysfs, name them by place, rescan on the daemon's events

Status: accepted, 2026-12-01.

## Context
The port map (#18 to #20) needs every physical socket, empty or not, and the daemon lists devices only. A rule matches a port by the kernel's name for it (`via-port`, `1-2`), which depends on the order the buses were numbered in and so changes between boots. [ADR 0005](0005-flatpak-sandbox.md) found `/sys/bus/usb/devices` readable in the Flatpak with no permission, `inotify` on sysfs silent, `/run/udev` invisible, and kernel uevents inside the sandbox untried. The layout was read on a Fedora host (a VM with an xHCI controller) and from the kernel's documentation: a hub's ports are directories `usb<bus>-port<n>` (`<bus>-<chain>-port<n>` below a root hub) in its interface directory, each with `connect_type`, `location`, `peer`, `device` (when something is in it) and, only where the firmware gives one, `physical_location`.

## Decision
- `core::ports::scan(root)` reads the tree under a `/sys`-shaped root (a captured tree in tests) into a `Map` of `Port`s. It walks from each root hub through every hub, takes every port directory whether or not a device is in it, and joins two ports into one socket when the kernel's `peer` link says they are the two halves. A port with no peer stands alone.
- A port's id is the controller's place in the device tree with every PCI bus number removed (`pci0000:00/02.1/00.0`), `#`, and the port chain of the socket's USB 2 half (`1.3`); `+ss` follows when only a USB 3 half exists. Bus numbers are left out because they follow the order controllers were found in, which a late Thunderbolt or USB4 controller changes, and the USB 3 root hub is not always the higher number. The USB 2 half names the socket because the two root hubs can number a socket's ports differently, but the USB 2 chain does not depend on the USB 3 root hub. A dock's ports are named by the chain through the dock, so the same dock in another socket has other ids; the dock's own socket is `Port::parent` of each of them.
- A port is behind a removable hub when the hub, or one above it, is in a port that is not `hardwired` and does not say `removable: fixed`. A hub wired into the computer (an internal camera hub) is not a dock.
- A map is read when the caller asks. `rescan_needed` names the daemon events that call for it: a device inserted or removed (the daemon reports hubs and docks as devices) and a restarted daemon. The app compares the new map with the old (`Map` is `PartialEq`) and updates only when they differ. Nothing in `core` uses udev, `inotify` or a netlink socket.
- In the Flatpak the same read works with no permission and no ADR 0005 change; a hub's removal and a dock's arrival reach the app through the daemon, which the sandbox is allowed to reach.

## Consequences
- With no daemon running there are no events, so the map changes only when something asks for a scan, for instance when the window gets focus or the daemon starts; the app is not useful without a daemon, so it does not poll.
- Device names from sysfs are untrusted and go through `devices::text::sanitize`; serial numbers are not read.
- Kernels before the `peer` link, or hardware that gives none, show a socket as two ports (one marked `+ss`); the map is still correct per bus.
- `physical_location` is optional everywhere; the port map (#18) has to draw a socket it knows nothing of, and a VM.
- Whether a kernel uevent socket delivers inside the sandbox stays untried; if the daemon's events ever prove insufficient, a change that adds it records the result in a new ADR.

## Alternatives
- Key a socket by bus number and port (`1-2`): breaks on renumbering.
- Key it by `physical_location`: most hardware has none.
- Watch with udev (`libudev`, `udevadm monitor`) or a netlink socket: needs `/run/udev` or an untried grant in the Flatpak, and the daemon already reports the same events.
- Poll sysfs on a timer: wasted work for an event the daemon already sends.
- Ask `usbguard` for the port: its device list has the name of the port a device is in and nothing about empty ones.
