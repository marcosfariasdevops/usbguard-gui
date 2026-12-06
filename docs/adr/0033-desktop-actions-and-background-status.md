# 0033: Desktop-file actions change the protection state, and the Flatpak says it as its background status

Status: accepted, 2026-12-06. Amends [ADR 0008](0008-desktop-integration.md) (what the desktop around the window offers), [ADR 0030](0030-gnome-frontend-stack.md) ("No tray on GNOME": who sets the Background portal's status message, and what the launcher offers in a tray's place) and follows [ADR 0024](0024-frontend-boundary-and-identity.md), [ADR 0026](0026-user-facing-text-in-core.md) and [ADR 0032](0032-gnome-application-is-non-unique.md). #322 asked for it.

## Context
Without a tray ([ADR 0030](0030-gnome-frontend-stack.md)) the GNOME app runs in the background with nothing on screen that shows the protection state or changes it. Two things of the desktop fill that place, and neither is a toolkit's: the status message an app gives the Background portal, which GNOME's Background Apps list shows, and the actions of a desktop file, which a launcher offers on the app's icon. Both are about the session's state and the session bus, which are the shared code's ([ADR 0024](0024-frontend-boundary-and-identity.md)).

Facts used (read on 2026-12-06):
- The Desktop Entry Specification gives an action group (`[Desktop Action <name>]`) three keys, `Name`, `Icon` and `Exec`. It has no key that shows an action only where something holds (`TryExec`, `OnlyShowIn` and `Hidden` are the main group's), so an action is listed on every system or on none.
- With `DBusActivatable=true` a launcher calls `org.freedesktop.Application` on the app's id instead of running `Exec`, and the bus starts the app from a D-Bus service file when it does not run. Without it the launcher runs the action's `Exec`.
- Flatpak exports the desktop file with `Exec` rewritten in every group (to `flatpak run --command=<program> <app id> <arguments>`) and keeps `Name`, `Icon` and `Exec` of an action group.
- `StartupNotify` is a key of the main group. An action group cannot hold it (`desktop-file-validate` refuses the file), and GLib launches an action with the main group's value (`g_desktop_app_info_launch_action` runs the action's `Exec` through the launch of the app itself, which asks for a startup id when `StartupNotify` is true). mutter gives up a startup sequence that no window ends after 15 seconds (`STARTUP_TIMEOUT_MS`).
- `org.freedesktop.portal.Background.SetStatus` (version 2 of the interface) takes `message`: "a single line that can be presented to the user in a list", which "must not exceed 96 characters". It is for a sandboxed app.

## Decision
### Three actions in each desktop file, started by Exec
Each packaged frontend's desktop file lists `Actions=protect;lock;pause;`: **Protect** (back to Protected), **Lock** (Locked) and **Pause for 15 Minutes** (Paused for 15 minutes: a launcher's menu has no place to ask how long). Each action's `Exec` is the frontend's program with `--action=<name>`. The desktop files are not `DBusActivatable`:
- that launch is an ordinary second launch, which core already handles: `start_up` reads the argument, and claiming the single instance hands the action to the app that runs with `org.freedesktop.Application.ActivateAction` (`crates/core/src/desktop/instance.rs`) in place of `Activate`, then exits 0. When no app runs, the launch becomes the app and does the action itself once it knows the protection state. One path works natively and in the Flatpak, whose exported `Exec` runs the same program;
- `DBusActivatable` would need a D-Bus service file per frontend in every package and in each Flatpak, would start the app from the bus's environment rather than the launcher's, and would move autostart and `--autostart` to the same mechanism. It buys nothing the `Exec` path lacks. `ActivateAction` is still served, so a caller on the bus reaches the running app the same way.

The running app's `ActivateAction` reports the action to the session (`Heard::Action`) and does not raise the window. The session changes the state with the calls the status icon's menu and the window make (`protect` for Protected and Locked, `pause` for Paused), so the answers are the same ones: a lock-out question shows the window, Paused asks for the password through the Helper. An action asked for before the state is known waits for it, at most 30 seconds (`ACTION_WAIT`, a part of the session a test sets), and is not done later than that: it is dropped, and says what was still missing, the service not reached or its state not known in time. One action waits at a time: one asked for while another waits takes its place, so the last one wins, as the last click in a menu does.

A launch for an action with no app running is a launch like any other: it becomes the app, shows its window as a launch from the menu does, and does the action. Only an action handed to an app that runs leaves the window as it is.

### Pause is always listed and fails clearly
A desktop file cannot leave Pause out where Paused is not offered (no Helper, or no systemd, [ADR 0025](0025-helper-keeps-paused-and-the-active-preset.md)). The honest choice between listing it nowhere and listing it everywhere is to list it and say why it did nothing: where Paused cannot be offered, or the daemon is not reached, the action changes nothing and the session shows a notification, "Protection not changed", with the reason. For Pause the window gets the outcome it gets from its own menu, since the same call is made. An action given up before any call (the daemon not reached, or the wait over) has no outcome: a window that is on screen says the reason in passing (`Order::Say`) beside the notification, and a closed one is told nothing.

### The action names are messages of the one catalog
The names are user-facing text, so they are messages of core (`Message::DesktopAction`, [ADR 0026](0026-user-facing-text-in-core.md)), extracted into `po/usbguard-gui.pot` like every other. The desktop file in `packaging/` holds their English, written as a launcher shows it (header capitalization, which both desktops ask of a menu item), and a test of core fails when the file and the messages differ. `scripts/package/desktop.sh` prints the file with a `Name[<lang>]` line for each action a `po/<lang>.po` translates; the packages and the Flatpaks install that. The other words of the desktop files (`Name`, `GenericName`, `Comment`, `Keywords`) stay untranslated, as before.

### The background status is the session's, set by core in the Flatpak
The desktop seam gets a part, `BackgroundStatus`: the session shows the protection state's name through it (Protected, Locked, Paused, Custom, Not connected, or that protection could not be turned back on), at the start and on each change, from the app that runs the background part only. The time Paused has left is not in it. The default part (`desktop::system`) calls `SetStatus` on the session bus with zbus when the app runs in the Flatpak, with the message cut to one line of 96 characters, and does nothing natively, where no list of background apps takes a status. No frontend calls a portal: the GNOME frontend gets the status by keeping the part `system` gives it, and the KDE Flatpak sets it too, for any desktop that shows it.

## Consequences
- In the GNOME Flatpak, Background Apps shows the protection state, and the launcher's actions change it with the window closed. The same actions are on the KDE app's icon.
- The single-instance claim takes the action as well as the token, and `Launch` carries the action a first launch was started for.
- Pause is on the launcher on a system where it cannot work, and says so when chosen.
- The GNOME desktop file keeps `StartupNotify=true`, which a plain launch needs, and an action cannot opt out of it. An action handed to the app that runs shows no window, so nothing ends the startup sequence of that launch: the desktop's launch feedback for it lasts until the desktop gives it up (15 seconds in mutter). Turning the key off would take the feedback from every plain launch, and ending the sequence without a window is a toolkit's call that the shared code cannot make.
- A portal older than version 2 of the Background interface has no `SetStatus`: the call fails, is logged, and nothing else changes.
- Packaging has one more step, `scripts/package/desktop.sh`, and needs gettext's tools where it runs, which the catalog's step already does.

## Alternatives
- `DBusActivatable=true` with a service file: see above.
- GApplication actions exported by the GNOME frontend: a second D-Bus activation beside core's, which [ADR 0032](0032-gnome-application-is-non-unique.md) rules out, and nothing for the KDE app.
- Leaving Pause out of the desktop files: the most useful of the three with the window closed would be missing where it works.
- The status set by the GNOME frontend through libportal or ashpd: a D-Bus call in a frontend, which the boundary forbids, and a second portal client beside core's.
