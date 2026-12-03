# 0008: Tray, notifications and screen lock in Rust over zbus, with the text from QML

Status: accepted, 2026-12-01; the app is a `QApplication` since [ADR 0018](0018-qapplication-for-the-desktop-style.md); amended by [ADR 0024](0024-frontend-boundary-and-identity.md): the rules for the tray, the notifications, closing and Quit are the session's, behind a seam a frontend can implement, and one app per session runs them; amended by [ADR 0025](0025-helper-keeps-paused-and-the-active-preset.md): the baseline is the one the Helper's hold reports, and Quit does not end Paused; amended by [ADR 0026](0026-user-facing-text-in-core.md): the words of the tray and the notifications come from the shared crates' catalog, not from QML; amended by [ADR 0028](0028-standard-libraries-and-own-integrations.md) where a later issue switches an integration to a standard crate.

## Context
The tray icon (#12), the notification for a blocked device (#14), autostart and a single instance (#15) and Locked while the screen is locked (#16) all talk to the desktop rather than to USBGuard. KDE's own classes for this (`KStatusNotifierItem`, `KNotification`) are C++ and want a `QApplication` with widgets; the app is a `QGuiApplication` built by Cargo ([ADR 0002](0002-stack.md)). The `ksni` crate implements the tray in Rust, but on `zbus` 5 and tokio, while `core` already uses `zbus` 6 with its own runtime. In the Flatpak the services differ: notifications and the screen lock have portals that cost no permission, the tray needs `--talk-name=org.kde.StatusNotifierWatcher` ([ADR 0005](0005-flatpak-sandbox.md)).

## Decision
- `core::desktop` implements the three on the session bus with the `zbus` 6 the daemon client uses: the `org.kde.StatusNotifierItem` and `com.canonical.dbusmenu` interfaces, registered with the watcher by the unique bus name; `org.freedesktop.Notifications` natively and the Notification portal in the Flatpak; `org.freedesktop.ScreenSaver` natively and the Inhibit portal's monitor in the Flatpak, each signal matched to the sender that owns the name so another session process cannot fake a lock change. It runs on a thread of its own and reports events; the tests serve the tray on a socket pair and read it back as a panel would.
- The QML writes every word the tray and the notifications show and passes it as JSON (`Look`, `MenuItem`, `Note`), so translation stays in QML ([ADR 0006](0006-translations-with-ki18n.md)) and `core` holds no UI text. The bridge (`crates/frontend-kde/src/desktop.rs`) only converts and forwards.
- A click on the icon shows or hides the window; everything else is in its menu (a popup anchored to the icon is not possible on Wayland): Open, Protected and Locked, the devices, Quit. The state shows as the icon's shape (`security-high`, `object-locked`, `security-low`, `security-medium`, `dialog-error`) and as text in the title and tooltip, never by colour alone.
- While a tray shows the icon, closing the window hides it and the app keeps running; without a tray, closing quits as before. Quit asks first and says that USBGuard keeps protecting but notifications stop.
- The protection state is derived in `core::protection` from the two parameters against the values found when the daemon was first reached since it started (its configuration, unless something changed them before the app connected), or against the values a stored hold goes back to ([ADR 0010](0010-paused-ends-on-its-own.md)); a change made elsewhere is followed through `PropertyParameterChanged`. A failure to turn protection back on leaves the icon in an error state until a later change succeeds, never Protected.
- Device text in a notification is plain: core cleans and cuts it as for the list, and a server that reads markup in the body gets it escaped. While the screen is locked a notification has no buttons.

## Consequences
- One D-Bus stack and one runtime model for the whole app; no tokio, no second `zbus`, no C++ beyond localization.
- The tray and its menu are ours to keep to the specification; Plasma's and the AppIndicator extension's hosts read the same interfaces.
- On a desktop without a `StatusNotifierWatcher` (GNOME without the extension), or with a watcher and no host that draws its items (a panel without a system tray), there is no icon and the window stays the main surface, as before.
- A Locked or Paused found at start is judged against the stored hold, as [ADR 0010](0010-paused-ends-on-its-own.md) says; with no hold, those values are the baseline and read as Custom when they let unknown devices in, as Protected otherwise.

## Alternatives
- `ksni`: a second `zbus` major version and tokio for one feature.
- A C++ shim around `KStatusNotifierItem` and `KNotification`: KDE's look and its notification settings for free, but widgets, more C++ in a Rust project, two more frameworks in every package, and no portal path in the Flatpak.
- Building the menu text in Rust: puts translated text where ADR 0006 says there is none.
