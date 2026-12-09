//! The GNOME frontend (ADR 0030): an `AdwApplication` and its window, built from the Blueprint files under `ui/`, over
//! the session every frontend starts (ADR 0024).

use std::cell::Cell;

use adw::prelude::*;
use gtk::{gio, glib};
use usbguard_gui_core::about;
use usbguard_gui_core::text::pages::app;
use usbguard_gui_session::desktop as seam;
use usbguard_gui_session::{Session, StartUp, start_up};

mod activity;
mod devices;
mod generate;
mod guide;
mod interrupted;
mod mark;
mod ports;
mod preset_editor;
mod preset_review;
mod presets;
mod protection;
mod question;
mod rules;
mod session;
mod settings;
mod text;
mod window;

fn main() -> glib::ExitCode {
    let mut desktop = seam::system(&session::IDENTITY);
    // the session writes the notifications' words in GNOME's form
    desktop.words = Some(text::plain);
    // why: GNOME Shell draws no tray icon without an extension, and the app does not depend on one (ADR 0030)
    desktop.status_icon = None;
    // without a status icon the app runs in the background its own way: closing the window keeps it running, and a
    // change of the protection state is told by a notification (ADR 0030); the session decides both from this
    let started = match start_up(&session::IDENTITY, desktop, true) {
        StartUp::Run(started) => started,
        up => return exit_code(up.exit_code().unwrap_or_default()),
    };
    register_resources();

    // why: the single instance is core's, claimed by start_up under the app id (ADR 0024); a unique GApplication would
    // try to own the same name on the session bus
    let app = adw::Application::builder()
        .application_id(session::IDENTITY.app_id)
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    add_actions(&app);
    let started = Cell::new(Some(started));
    // the app keeps running with its window hidden until the session says to quit (ADR 0030)
    let held = Cell::new(None);
    app.connect_activate(move |app| {
        if let Some(started) = started.take() {
            let window = window::Window::new(app);
            session::start(started, &window);
            window.say_section();
            held.set(Some(app.hold()));
        }
    });
    app.connect_shutdown(|_| session::stop());
    // why: the arguments are the shared code's (--verbose, --autostart), read by start_up; GApplication would refuse them
    let code = app.run_with_args::<&str>(&[]);
    session::exit_code().map_or(code, exit_code)
}

fn register_resources() {
    gio::resources_register_include!("resources.gresource")
        .unwrap_or_else(|e| unreachable!("the resource bundle is built into the binary: {e}"));
}

fn exit_code(code: i32) -> glib::ExitCode {
    glib::ExitCode::from(u8::try_from(code).unwrap_or(1))
}

/// The app's actions and their shortcuts: Preferences, About and Quit, in the primary menu, and the keys of pages.
fn add_actions(app: &adw::Application) {
    let quit = gio::ActionEntry::builder("quit")
        .activate(|_: &adw::Application, _, _| session::with(Session::quit))
        .build();
    let preferences = gio::ActionEntry::builder("preferences")
        .activate(|app: &adw::Application, _, _| {
            if let Some(window) = app.active_window().and_downcast::<window::Window>() {
                window.show_settings();
            }
        })
        .build();
    let about = gio::ActionEntry::builder("about")
        .activate(|app: &adw::Application, _, _| {
            about_dialog().present(app.active_window().as_ref());
        })
        .build();
    app.add_action_entries([quit, preferences, about]);
    app.set_accels_for_action("app.quit", &["<Control>q"]);
    app.set_accels_for_action("app.preferences", &["<Control>comma"]);
    app.set_accels_for_action("window.close", &["<Control>w"]);
    // the KDE frontend's New preset, Refresh and Save, with GNOME's standard keys (HIG): New Ctrl+N, Reload Ctrl+R
    // (F5 as well, which KDE's Refresh uses), Save Ctrl+S in the text of a preset (the dialog's own, `preset_editor`)
    app.set_accels_for_action("win.new-preset", &["<Control>n"]);
    app.set_accels_for_action("win.refresh-ports", &["F5", "<Control>r"]);
}

/// About `USBGuard` GUI, with the facts of the KDE About page: the app's identity is core's and its icon this app's own
/// id; the dialog's own labels are libadwaita's.
fn about_dialog() -> adw::AboutDialog {
    adw::AboutDialog::builder()
        .application_name(about::TITLE)
        .application_icon(session::IDENTITY.app_id)
        .version(about::VERSION)
        .developer_name(about::AUTHOR)
        .developers([format!("{} <{}>", about::AUTHOR, about::AUTHOR_EMAIL)])
        .copyright(about::COPYRIGHT)
        .license_type(match about::LICENSE {
            "GPL-3.0-or-later" => gtk::License::Gpl30,
            _ => gtk::License::Unknown,
        })
        .comments(text::app(app::Fixed::Description))
        .build()
}

#[cfg(test)]
mod tests;
