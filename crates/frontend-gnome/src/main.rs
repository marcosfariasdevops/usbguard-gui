//! The GNOME frontend (ADR 0030): an `AdwApplication` and its window, built from the Blueprint files under `ui/`.

use adw::prelude::*;
use gtk::{gio, glib};

mod window;

const APP_ID: &str = "dev.marcosfarias.UsbguardGui.Gnome";

fn main() -> glib::ExitCode {
    gio::resources_register_include!("resources.gresource")
        .unwrap_or_else(|e| unreachable!("the resource bundle is built into the binary: {e}"));
    let app = adw::Application::builder().application_id(APP_ID).build();
    app.connect_activate(|app| window::Window::new(app).present());
    app.run()
}
