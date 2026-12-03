# 0029: The screen lock is read from every source the desktop serves, and offered only where one exists

Status: accepted, 2026-12-03. Amends [ADR 0008](0008-desktop-integration.md) (where the app learns that the screen is locked) and fills the screen-lock row of [ADR 0028](0028-standard-libraries-and-own-integrations.md). Builds on [ADR 0005](0005-flatpak-sandbox.md). #284 implements it behind the `ScreenLock` part of the desktop seam ([ADR 0024](0024-frontend-boundary-and-identity.md)).

## Context
Locked while the screen is locked ([ADR 0008](0008-desktop-integration.md)) needs the app to hear of the lock. It listened to `org.freedesktop.ScreenSaver` natively and to the Inhibit portal's monitor in the Flatpak. That name reports a lock only where the lock screen itself serves it, which is Plasma. Evidence is marked **run** (on this Plasma session) or **read** (in the upstream source of 2026-12-03, not run); the sources are kscreenlocker, xdg-desktop-portal-kde, gnome-shell, gnome-session, gnome-settings-daemon, xdg-desktop-portal-gtk, cosmic-greeter, cosmic-idle, xdg-desktop-portal-cosmic and systemd.

| | Plasma | GNOME | COSMIC |
|---|---|---|---|
| `org.freedesktop.ScreenSaver` | **run**, **read**: kscreenlocker's `GetActive` and `ActiveChanged` | **read**: gnome-settings-daemon's proxy, inhibit only; `GetActive` returns `NotSupported`, no signal | **read**: cosmic-idle, inhibit only; no state, no signal |
| `org.gnome.ScreenSaver` | not served | **read**: gnome-shell, `ActiveChanged` | not served |
| logind `LockedHint` | **run**, **read**: set by kscreenlocker | **read**: set by gnome-shell when the lock is requested, not for an account without a password | **read**: nothing sets it (not cosmic-greeter, -comp, -idle, -settings-daemon or -session) |
| logind `Lock` and `Unlock` signals | requests to the locker, not state | requests to the locker, not state | **read**: cosmic-greeter locks on `Lock`; it does not report a lock or its own unlock |
| Inhibit monitor | **run**: xdg-desktop-portal-kde, from `ActiveChanged` | **read**: xdg-desktop-portal-gtk, from `org.gnome.ScreenSaver` | **read**: no backend of its own, falls to the gtk one, which finds neither GNOME name: `screensaver-active` stays false |

Timing on Plasma (**run**, three lock and unlock cycles, millisecond clock): `AboutToLock` and `ActiveChanged(true)` arrive in the same millisecond, `LockedHint` 1 ms later, the portal's `StateChanged` 4 to 9 ms after `ActiveChanged`. On unlock `ActiveChanged(false)` and `LockedHint` arrive within 1 ms, the portal within 2 ms. That kscreenlocker emits `ActiveChanged(true)` right after it starts the lock process, and sets the hint after that, is **read**; whether the surface is already up at that moment was not measured. On GNOME gnome-shell sets the hint when the lock is requested and emits `ActiveChanged(true)` only when the lock screen is shown, which its own comment puts about 0.3 s later (**read**).

No single source works on all three desktops, and on COSMIC none does.

## Decision
- **Native: the app listens to every source the desktop serves.** They are logind's `LockedHint` (the session object `/org/freedesktop/login1/session/auto` on the system bus, read at the start and followed through `PropertiesChanged`), `org.freedesktop.ScreenSaver` where its `GetActive` answers, and `org.gnome.ScreenSaver` where the name has an owner. The screen counts as locked as soon as any one of them says locked, and as unlocked when none does. The sources come first at different times (the hint first on GNOME, `ActiveChanged` first on Plasma), so taking the first one gives the earliest lock on both; and the two errors are not equal: a lock reported too early or too long blocks the devices plugged in meanwhile and costs the user one device, while a lock reported too late lets a device in. A source that loses its owner counts as unlocked, as [ADR 0008](0008-desktop-integration.md) already resets the state on a change of owner. The order of the sources only matters for the first read; there is no fallback chain because none of them alone covers a desktop.
- **Offered only where a source exists.** The setting is available when `org.freedesktop.ScreenSaver.GetActive` answers or `org.gnome.ScreenSaver` has an owner. `LockedHint` alone does not make it available, since a hint nobody sets reads like a screen never locked (COSMIC). Where neither answers, the setting is shown as unavailable and says why (no source on this desktop), and Locked while the screen is locked does nothing. A desktop that serves one of the two names without being listed here works without a change.
- **Flatpak: the Inhibit portal's monitor, as before, with no new permission.** logind needs `--system-talk-name=org.freedesktop.login1`, which [ADR 0005](0005-flatpak-sandbox.md) does not grant, and the portal covers Plasma and GNOME. The names cannot be probed from the sandbox, so the setting is offered when `XDG_CURRENT_DESKTOP` (a colon-separated list; #284 confirms the sandbox keeps it) contains `KDE` or `GNOME`. On any other desktop, an unknown one or COSMIC, it is unavailable: the monitor would answer and report false for ever, which is a feature that silently does nothing.
- **Sender check.** [ADR 0008](0008-desktop-integration.md)'s guard holds for each source: a signal counts only from the owner of its name, and the system bus's policy keeps a session process from sending as `org.freedesktop.login1`. The hint's value is another matter: logind lets any process of the session's user call `SetLockedHint` (**read**), so it can be set to false by a stranger. That does not weaken the rule above, since the other sources still say locked; and a process that can silence every locker is a hostile user session, which is outside what Locked protects against (a device).
- **No client crate.** Two members of one interface (a property, its change signal) are a `#[proxy]` of a few lines over the zbus 6 the app has. `logind-zbus` was not measured.
- **The portal's request carries `session_handle_token`**, as the code does now: without it xdg-desktop-portal 1.22.1 aborts on `CreateMonitor` (**run**, `xdp-session.c:296`, restarted by systemd).

## Consequences
- Plasma and GNOME work natively and in the Flatpak; COSMIC and desktops with no source show the setting as unavailable until the desktop reports the lock (cosmic-greeter setting `LockedHint` would be enough on the native side).
- The screen-lock part of the seam reports three sources' state and one flag, available or not; its frontends show the setting from the flag and add no probe of their own.
- The native code gains a system-bus connection for one proxy; the Flatpak's manifest does not change.
- A lock the desktop does not announce through any of these (a lock by `loginctl lock-session` that no locker acts on) is not followed.

## Alternatives
- logind alone: one code path, but on COSMIC it cannot be told from a screen that is never locked, and on Plasma it arrives after `ActiveChanged`.
- The Inhibit portal's monitor everywhere: no grant and one path, but it needs a portal and a backend on the host, it is later than the sources it reads (4 to 9 ms on Plasma, and the GNOME backend reads the late signal), and it is false for ever on COSMIC.
- `org.freedesktop.ScreenSaver` alone, as before: silent on GNOME and COSMIC.
- logind's `Lock` and `Unlock` signals: requests, not state; COSMIC's locker unlocks without telling logind.
- Unlocked only when logind says so: a passwordless GNOME account never sets the hint, and the screen would stay Locked.
