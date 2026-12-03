# 0029: The screen lock is read from every source the desktop serves, and offered only where one exists

Status: accepted, 2026-12-03. Amends [ADR 0008](0008-desktop-integration.md) (where the app learns that the screen is locked) and fills the screen-lock row of [ADR 0028](0028-standard-libraries-and-own-integrations.md). Builds on [ADR 0005](0005-flatpak-sandbox.md). #284 implements it behind the `ScreenLock` part of the desktop seam ([ADR 0024](0024-frontend-boundary-and-identity.md)).

## Context
Locked while the screen is locked ([ADR 0008](0008-desktop-integration.md)) needs the app to hear of the lock. It listened to `org.freedesktop.ScreenSaver` natively and to the Inhibit portal's monitor in the Flatpak. That name reports a lock only where the lock screen itself serves it, which is Plasma. Evidence is marked **run** (on Plasma 6.8, Fedora 45) or **read** (in the upstream source of 2026-12-03, not run); the sources are kscreenlocker, xdg-desktop-portal-kde, gnome-shell, gnome-session, gnome-settings-daemon, xdg-desktop-portal-gtk, cosmic-greeter, cosmic-idle, xdg-desktop-portal-cosmic and systemd.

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
Each point below is what #284 implements.

- **Native: the app listens to every source the desktop serves.** They are logind's `LockedHint`, `org.freedesktop.ScreenSaver` and `org.gnome.ScreenSaver`. The screen counts as locked as soon as any one of them says locked, and as unlocked when none does. The hint comes first on GNOME and `ActiveChanged` first on Plasma, so taking the first one gives the earliest lock on both. The two errors are not equal: a lock reported too early or too long blocks the devices plugged in meanwhile and costs the user one device, while a lock reported too late lets a device in. There is no fallback chain, because no source alone covers a desktop.
- **What is evaluated, and when.** A locker is evidenced when `org.freedesktop.ScreenSaver.GetActive` answers successfully (GNOME's proxy answers `NotSupported`, which does not count) or `org.gnome.ScreenSaver` has an owner. The two names are watched through `NameOwnerChanged`, and the evidence is evaluated at the start and again at every change of owner of either name, not only once. The setting is available while a locker is evidenced. The hint counts as a source only while a locker is evidenced, which bounds a hint left true by a locker that crashed. Where no locker is evidenced the setting is unavailable (COSMIC) and Locked while the screen is locked does nothing; the setting shows the reason as a `Message` variant in `crates/core/src/text/message` ([ADR 0026](0026-user-facing-text-in-core.md)), so every frontend says the same words. A desktop that serves one of the two names without being listed here works without a change.
- **A source that loses its owner keeps its last state** until its name has an owner again, and is then asked afresh: the signal is listened to first and `GetActive` (or the property) asked after, as `owner::follow` orders its first read. A lock is never dropped because a service restarted, which fails closed.
- **logind is read on the system bus, on the session's real path.** The app resolves it (`GetSessionByPID`, or the `Id` of `/org/freedesktop/login1/session/auto`), reads `LockedHint` and matches `PropertiesChanged` on that path with `arg0` `org.freedesktop.login1.Session`, from the owner of `org.freedesktop.login1`, which `owner::follow` tracks on a system-bus connection. The app has no such connection today; this adds one, for this proxy. logind absent (no systemd, elogind without the property, a refused call) means that source is absent, not an error.
- **Flatpak: the Inhibit portal's monitor, as before, with no new permission.** logind needs `--system-talk-name=org.freedesktop.login1`, which [ADR 0005](0005-flatpak-sandbox.md) does not grant, and the portal covers Plasma and GNOME. The names cannot be probed from the sandbox, so the setting is offered when `XDG_CURRENT_DESKTOP`, split at the colons, has a token equal to `KDE` or `GNOME`, compared without regard to case (the sandbox keeps the variable: `flatpak run --command=sh` on Flatpak 1.18.6 prints `KDE` on Plasma). On any other desktop, an unknown one or COSMIC, it is unavailable: the monitor answers and reports false for ever. A `CreateMonitor` that fails also makes it unavailable. The request carries `session_handle_token`: without it xdg-desktop-portal 1.22.1 aborts (**run**, `xdp-session.c:296`, restarted by systemd).
- **Sender check.** The guard of [ADR 0008](0008-desktop-integration.md) holds for each source: a signal counts only from the owner of its name, and the system bus's policy keeps a session process from sending as `org.freedesktop.login1`. The guard cannot tell who called `SetLockedHint`: logind lets any process of the session's user set it, true or false (**read**). A forged false is outweighed by the other sources while a locker says locked. A forged true holds Locked until it is set back: a denial of service inside the user's own session, which fails closed and is accepted; a process that can do it can already do far more to that session.
- **No client crate.** The one property and its change signal are a `#[proxy]` of a few lines over the zbus 6 the app has. `logind-zbus` was not measured.

### Tests for #284
Fakes: a private bus standing in for the system bus with a fake logind (a session object, `LockedHint`, `PropertiesChanged`, `GetSessionByPID`), a fake `org.gnome.ScreenSaver`, and a fake `org.freedesktop.ScreenSaver` whose `GetActive` answers true, false or `NotSupported`.
- A `PropertiesChanged` forged by another sender is ignored; one from logind's owner counts.
- A source loses its owner while locked: the state stays locked; when the name returns it is asked afresh and follows the answer.
- The hint forged false while another source says locked: still locked.
- The hint true with no locker evidenced: not locked, and the setting unavailable.
- A COSMIC-like bus (inhibit-only `org.freedesktop.ScreenSaver`, no GNOME name): unavailable, with the `Message` for the reason.
- Evidence arriving or leaving after the start (a name appearing, an owner change) changes the availability.
- logind absent or refusing the call: that source is absent, the others still work.
- The Flatpak matrix of `XDG_CURRENT_DESKTOP`: `KDE`, `GNOME`, `ubuntu:GNOME`, `gnome`, `X-Cinnamon`, `COSMIC`, empty and unset.
- `CreateMonitor` failing: unavailable.

## Consequences
- Plasma and GNOME work natively and in the Flatpak; COSMIC and desktops with no locker show the setting as unavailable until the desktop reports the lock.
- The screen-lock part of the seam reports the state and an availability with its reason; frontends show the setting from them and add no probe of their own.
- The native side gains a system-bus connection for one proxy and its sender guard; the Flatpak's manifest does not change.
- A lock the desktop does not announce through any of these (a `loginctl lock-session` that no locker acts on) is not followed.

## Alternatives
- logind alone: one code path, but on COSMIC it cannot be told from a screen that is never locked, and on Plasma it arrives after `ActiveChanged`.
- The Inhibit portal's monitor everywhere: no grant and one path, but it needs a portal and a backend on the host, it is later than the sources it reads (4 to 9 ms on Plasma, and the GNOME backend reads the late signal), and it is false for ever on COSMIC.
- `org.freedesktop.ScreenSaver` alone, as before: silent on GNOME and COSMIC.
- logind's `Lock` and `Unlock` signals: requests, not state; COSMIC's locker unlocks without telling logind.
- Unlocked only when logind says so: a passwordless GNOME account never sets the hint, and the screen would stay Locked.
- Asking cosmic-greeter to set `LockedHint` would make logind alone enough on COSMIC; it is upstream's to do.
