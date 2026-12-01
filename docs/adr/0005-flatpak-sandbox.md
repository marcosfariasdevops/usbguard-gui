# 0005: What the Flatpak can reach, and the permissions it asks for

Status: accepted, 2026-12-01.

## Context
The Flatpak (`packaging/flatpak/dev.marcosfarias.UsbguardGui.yml`, [ADR 0003](0003-packaging-and-releases.md)) reached only `org.usbguard1`. The tray, notifications, screen lock, autostart, the port map and the first-run checks each need something the sandbox may hide. This was tried on a Fedora KDE Plasma 6 Wayland host, with the app's own Flatpak and the KDE 6.11 runtime, by running `gdbus` and `python3` inside it (`flatpak run --command=sh`) with and without extra permissions. USBGuard is not installed on that host, so what depends on a running `usbguard-dbus` comes from the upstream source (`third_party/usbguard`, 1.1.4) and is marked below.

## Findings
| Question | Result | Basis |
|---|---|---|
| `NameHasOwner` on the system bus | The proxy answers `false` for any name the manifest does not grant, even one that is running (`org.freedesktop.login1`). With `--system-talk-name` it answers for that name. | tried |
| `ListActivatableNames` | Filtered to the granted names (`org.freedesktop.DBus` only without a grant; with a grant, the granted activatable names appear). So the check needs the same `--system-talk-name=org.usbguard1`. | tried |
| Calling a name that is not granted or not activatable | `ServiceUnknown` ("The name is not activatable"). The "not installed" and "not granted" cases look alike; the manifest always grants it, so the app reads it as not installed. | tried |
| A running `usbguard-dbus`, calls, signals | Granted names pass method calls and signals. The daemon's bus policy lets any user send to `org.usbguard1` (`src/DBus/org.usbguard1.conf`). | source |
| Who polkit sees | `usbguard-dbus` builds a `PolkitSystemBusName` from the D-Bus sender (`DBusBridge::isAuthorizedByPolkit`). From the sandbox the sender is the `xdg-dbus-proxy` connection, a host process of the same user started by `flatpak run` inside the user's session, so polkit resolves the user's session and the prompt goes to the host's agent. Not tried: it needs a daemon; #10 or #34 confirms it with the first real write. Not granted to the app: `org.freedesktop.PolicyKit1` (the daemon talks to polkit, the app never does). | source |
| `/sys/bus/usb/devices` | Readable without any permission, symlinks resolve to the PCI path (`/sys/devices/pci0000:00/.../usb1`), `connect_type`, `peer` and `location` are there; `physical_location` is absent on this host, as on other firmware. | tried |
| `/sys/class/input` | Readable without any permission, as `/sys/bus/usb/devices`: `inputN/name`, `id/bustype`, `capabilities/ev` and `capabilities/key` are there and the links resolve under `/sys/devices`. The lock-out guard counts built-in and Bluetooth input from it (#11). | tried |
| Hotplug of hubs and docks | `inotify` on sysfs does not report device changes, and `/run/udev` is not visible, so there is no udev database or monitor. A netlink uevent socket binds, but delivery inside the sandbox was not tried (no device was plugged in). The daemon reports every device, hubs included, through `DevicePresenceChanged`; the app rescans sysfs on it. | tried and source |
| State dir for the journal (#34) | `XDG_STATE_HOME` is `~/.var/app/dev.marcosfarias.UsbguardGui/.local/state`, writable with no permission, and kept across updates. | tried |
| Notifications | The `org.freedesktop.portal.Notification` portal (v1) needs no permission. `org.freedesktop.Notifications` is invisible without `--talk-name`; with it, it answers. | tried |
| Tray | `org.kde.StatusNotifierWatcher` is invisible without `--talk-name` and answers (`IsStatusNotifierHostRegistered` true) with it. A tray item registers by its unique bus name, so no `--own-name` is needed; not tried here (no tray code yet), #12 confirms it. | tried and source |
| Screen lock | `org.freedesktop.ScreenSaver` is invisible without `--talk-name`. The Inhibit portal (v3) has `CreateMonitor` and the `StateChanged` signal with `screensaver-active`, with no permission. | tried (interface present) |
| Autostart | The Background portal (v2): `RequestBackground` with `autostart`, `commandline` and `dbus-activatable` writes the host's autostart entry, after a one-time prompt. `~/.config/autostart` is not reachable from the sandbox. Not called here: it would change the host. | tried (interface present) and docs |
| Single instance | An app may own its own id (`dev.marcosfarias.UsbguardGui`) on the session bus with no permission. | docs |
| Host tools | `usbguard` and `systemctl` are not in the sandbox, only `gdbus` and the runtime's tools. | tried |

## Decision
- The Flatpak asks for: Wayland and fallback X11, IPC, `dri`, `--system-talk-name=org.usbguard1` and `--talk-name=org.kde.StatusNotifierWatcher` for the tray (#12). Nothing else today.
- No `--socket=system-bus`, no `--talk-name=org.freedesktop.PolicyKit1`, no `--filesystem=host`, `/sys` or `--device=all`: each was found unnecessary above.
- Features use the portal where one exists, so they cost no permission: notifications through the Notification portal, autostart through the Background portal (#15), screen lock through the Inhibit portal monitor (#16). The native package uses XDG autostart and `org.freedesktop.Notifications`; `core` hides the difference behind a trait with a fake.
- First-run checks (#10) use `NameHasOwner`, `ListActivatableNames` and the activation error on `org.usbguard1` only, as [ADR 0004](0004-usbguard-over-dbus.md) says; they work with the grant above. Any fix the app shows is a command for the host, never run from the sandbox.
- The port map (#17) reads sysfs directly and rescans on `DevicePresenceChanged`; it does not depend on udev.
- A feature that needs a permission not listed here adds it in its own change, with a new ADR that names this one.

## Consequences
- `--talk-name=org.kde.StatusNotifierWatcher` is the one grant a sandbox-only tray needs; on a desktop without a watcher (GNOME without the extension) the tray is absent and the window stays the main surface.
- A host that overrides the grant (`flatpak override`) gets no tray and the app still works.
- Rule changes other tools make are still found only by polling `listRules` ([ADR 0004](0004-usbguard-over-dbus.md)).
- Whether the polkit prompt really shows from the sandbox, and whether kernel uevents reach it, are checked by the first change that needs them; if either fails, that change records the fix here in a new ADR.

## Alternatives
- `--socket=system-bus`: lets the app call anything on the system bus; the one granted name is enough.
- `--talk-name=org.freedesktop.Notifications` and `org.freedesktop.ScreenSaver`: work, but each is a grant for something a portal already gives.
- `--filesystem=xdg-config/autostart`: writes the host's autostart file without the user's consent prompt.
- `--device=all` or `--filesystem=/sys` for the port map: sysfs reads need neither.
