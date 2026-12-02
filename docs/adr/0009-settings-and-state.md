# 0009: Settings and state in versioned TOML files, one app per session

Status: accepted, 2026-12-01; amended by [ADR 0024](0024-frontend-boundary-and-identity.md): directories, the autostart entry and the single instance are per frontend, under its own app id; amended by [ADR 0025](0025-helper-keeps-paused-and-the-active-preset.md): the Paused deadline and the active preset leave the state file for the Helper.

## Context
Autostart (#15), Locked while the screen is locked (#16), Paused's deadline (#13), and later presets (#22), the port map (#19, #20) and activity (#27) all keep something between runs, and #15 and #16 need a Settings page to change it. The rule-change journal already lives in the state directory ([ADR 0005](0005-flatpak-sandbox.md) found it writable in the sandbox). KConfig would bring another KDE Framework and C++ into a Cargo build ([ADR 0002](0002-stack.md)); `core` already has `serde`. #15 also asks that the app start with the session and that a second launch raise the first.

## Decision
- Settings live in `$XDG_CONFIG_HOME/usbguard-gui/settings.toml` (else `~/.config`), state in `$XDG_STATE_HOME/usbguard-gui/state.toml` (else `~/.local/state`), presets later in `$XDG_DATA_HOME/usbguard-gui`. In the Flatpak the same variables point under `~/.var/app/dev.marcosfarias.UsbguardGui`, with no permission.
- The state file holds the Paused deadline, the active preset, the preset an unfinished apply was moving to, and `unreviewed-presets`, the ids of imported presets not applied since (#72).
- Each file is TOML with a top-level `version` (1 now), read and written by `core::store`. A key that is missing takes its default; a key this version does not know is ignored.
- A file that cannot be read, is not TOML, has no `version` or has a newer one is reported on the Settings page and left untouched: the app runs on the defaults, changes last until it quits, and nothing is written to that file until the user fixes or removes it. Every write goes to a temporary file that is flushed and then renamed over the old one.
- The first run (no settings file) writes the defaults: start with the session on, start minimized to the tray on, Locked on screen lock off. Autostart is the XDG entry `~/.config/autostart/dev.marcosfarias.UsbguardGui.desktop` natively, and the Background portal's `RequestBackground` (which asks the user once) in the Flatpak; both start the app with `--autostart`, and only then does start minimized apply: launching from the menu always shows the window. If no tray appears within a few seconds, the window shows anyway.
- One app per session: the first run owns its app id on the session bus and serves `org.freedesktop.Application` at `/dev/marcosfarias/UsbguardGui`; a later launch calls `Activate` with its activation token and exits, and the first raises its window with that token, so Wayland lets it come to the front.
- Logging in only reads: the app makes no change at start, so no password prompt appears.

## Consequences
- Settings are plain text a user can read, back up or delete; a damaged file never costs the user their other settings without telling them.
- A newer file blocks saving rather than being downgraded; going back to an older version keeps the newer settings intact.
- Without a session bus the app runs without the single-instance guard, as before.

## Alternatives
- KConfig: KDE's own format and the standard place, but another framework and more C++; nothing here needs its cascading or kiosk features.
- One file for settings and state: state changes often (a deadline every Paused) and is not something to back up or sync; splitting follows XDG.
- Overwriting an unreadable file with defaults: the "silently overwritten" #39 rules out.
