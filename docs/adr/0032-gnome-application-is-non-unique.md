# 0032: The GNOME frontend's GApplication is non-unique; the single instance is core's

Status: accepted, 2026-12-03. Amends [ADR 0030](0030-gnome-frontend-stack.md) (how core's threads meet the GLib main loop) and follows [ADR 0024](0024-frontend-boundary-and-identity.md). Found building #221.

## Context
[ADR 0030](0030-gnome-frontend-stack.md) says that `gio::Application` "registers the app's id for activation and nothing else". [ADR 0024](0024-frontend-boundary-and-identity.md) gives the single instance to the shared code: `start_up` claims the frontend's app id as a well-known name on the session bus, through the desktop seam, before the frontend creates its application, and a second launch asks the first to show its window there. A unique `GApplication` with the same id tries to own that same name when it registers and to export `org.freedesktop.Application` at the id's path. The name is core's by then, so GApplication would take the first run for its primary instance and hand it its activation, and this run would end without a window.

## Decision
The GNOME frontend's `AdwApplication` takes the app id with `gio::ApplicationFlags::NON_UNIQUE`. It owns no name and activates nothing. It keeps the id for what GTK uses it for, such as the desktop file the windows name and the application's resources. The single instance, the raise of the first window by a second launch (`Order::Raise` with its activation token), autostart and the background name are core's, as for the KDE frontend. The program's arguments are core's too (`--verbose`, `--autostart`, read by `start_up`), so the application runs with none and GApplication parses nothing.

## Consequences
- The GNOME frontend has no second implementation of D-Bus activation, and the boundary of [ADR 0024](0024-frontend-boundary-and-identity.md) holds without an exception.
- `org.freedesktop.Application` at the app id's path is core's (`crates/core/src/desktop/instance.rs`), so an activation of the running app by its id reaches the session, as it does in the KDE app. Whatever GTK exports stays on its own connection's unique name, which nothing addresses.
- `gio::Application::hold`, which [ADR 0030](0030-gnome-frontend-stack.md) plans for running in the background without a tray (#227), works the same on a non-unique application.
