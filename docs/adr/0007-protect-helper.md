# 0007: Turn protection back on through a helper, loosen through the daemon

Status: accepted, 2026-12-01; amended by [ADR 0011](0011-block-what-paused-let-in.md), which adds `BlockDevice`, [ADR 0014](0014-helper-keeps-the-configured-policy.md), which keeps the daemon's configured policy, and [ADR 0015](0015-apply-rules-with-one-prompt.md), which adds `ApplyRules` behind a prompt, [ADR 0019](0019-authorize-before-reading-the-daemon.md), which asks polkit before the daemon is read, and [ADR 0020](0020-presets-in-a-root-owned-store.md), which gives the helper the preset store. Partly supersedes [ADR 0004](0004-usbguard-over-dbus.md) (no write is unattended) and adds a grant to [ADR 0005](0005-flatpak-sandbox.md); amended by [ADR 0025](0025-helper-keeps-paused-and-the-active-preset.md): the helper starts Paused behind its own prompt, keeps the hold and schedules the timer that ends it.

## Context
Every write in `usbguard-dbus` 1.1.4 (`appendRule`, `removeRule`, `applyDevicePolicy`, `setParameter`) is `auth_admin` for the active session, so every call is a password prompt and nothing is cached ([ADR 0004](0004-usbguard-over-dbus.md)). Paused has to end on its own (#13) and Locked has to switch on when the screen locks (#16): both are a `setParameter` call with nobody at the keyboard, or with the prompt behind the lock screen.

The daemon gives polkit only the action id, no details. A polkit rule that lets the session call `org.usbguard1.setParameter` therefore lets it set `ImplicitPolicyTarget=allow` (Paused) as freely as `block`.

Threat model: the attacker either holds a USB device and physical access (a stick that types, a device that claims an allowed ID), or runs code in the user's session and wants a device it controls let in. Code in the session can already do what the user can without a password; what it must not get is the power to let unknown devices in without one.

## Decision
- A small helper, `usbguard-gui-helper` (`crates/helper`), runs as root on the system bus as `dev.marcosfarias.UsbguardGui.Helper1`. The bus starts it on the first call (through systemd, hardened, where there is one) and it exits after a minute with no call. It has one method, `SetParameter(name, value) -> previous`, with the daemon's own names and values, and calls `usbguard-dbus` as root, which polkit always allows.
- It sets a value only when it is protective (`usbguard_gui_core::protect::protective`):
  - `ImplicitPolicyTarget` to `block` or `reject`; never `allow`.
  - `InsertedDevicePolicy` to `block` or `reject` (Locked) at any time; to `apply-policy` (leaving Locked) only while `ImplicitPolicyTarget` is not `allow`, so the policy decides and a device no rule matches stays out; never `keep`.
- The caller needs the helper's own polkit action `dev.marcosfarias.UsbguardGui.protect`: `yes` for the active session, `no` for an inactive or remote one. The helper asks polkit without letting it prompt, about the caller's bus name, after the value check, so a refused value costs nothing (before it, and before the daemon is read, since [ADR 0019](0019-authorize-before-reading-the-daemon.md)). An administrator can change the action's default with a polkit rule like any other.
- The app uses the helper for every change it accepts, and the daemon (with its prompt) for the rest: Paused, and a return to an administrator's baseline that is not protective. A change made with nobody present (Paused ending, Locked on screen lock) uses only the helper; when the helper is missing or refuses, the app shows an error state, never Protected. The features that need an unattended change are offered only while the helper is installed (`protect::installed`).
- The native packages install the helper as `/usr/libexec/usbguard-gui-helper` with its bus activation file, bus policy, systemd unit and polkit action (`packaging/helper`). The Flatpak cannot install a system service: it gets `--system-talk-name=dev.marcosfarias.UsbguardGui.Helper1` so it can use one a native package installed on the host, and otherwise does without.
- The GUI itself never runs as root.

## Consequences
- Turning protection back on (ending Paused, Locked, leaving Locked) never prompts; Paused still does, every time.
- Code in the user's active session can switch to Locked, end Paused, and leave Locked, all without a password. Leaving Locked lets in again what the policy allows: a device that copies an allowed device's ID gets in, as it would under Protected. It cannot make the daemon allow a device no rule matches. The value check and the change are two calls, so a loosening made through the daemon in between (with its prompt) is not undone.
- A root service to ship and keep safe: one method, no state, no files, bus-only, an empty capability set under systemd.
- A Flatpak-only install has no helper: Paused and Locked on screen lock are not offered there.

## Alternatives
- An opt-in polkit rule allowing `org.usbguard1.setParameter` for a group: no code to ship, but polkit cannot see the value, so it also allows Paused without a password to any process of a group member; that is the hole this ADR closes.
- `auth_admin_keep` on the daemon's action: a change to USBGuard's own policy file on every distro, still a prompt the first time, and the same blindness to the value.
- Talking to the daemon's IPC socket from the helper: a second protocol, and `IPCAllowedUsers` decides instead of polkit.
- A helper that also writes rules for presets: left to #30, which needs its own threat model.
