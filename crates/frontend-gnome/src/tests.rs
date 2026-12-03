//! The windows, dialogs and pages, created under a display: a template child named in Rust and missing in its
//! Blueprint file fails here, not when a user opens it (ADR 0030). GTK runs on one thread, so this is one test.

use gtk::gio;
use gtk::prelude::*;
use usbguard_gui_core::connection::State;
use usbguard_gui_session::{Event, Guide};

use crate::window::Window;

#[test]
fn the_window_its_pages_and_dialogs_build() {
    assert!(
        gtk::init().is_ok(),
        "no display: run the tests under one (xvfb-run)"
    );
    adw::init().ok();
    crate::register_resources();
    let app = adw::Application::builder()
        .application_id("dev.marcosfarias.UsbguardGui.Gnome.Tests")
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    // why: a window joins an application once its startup has run, which registering emits
    assert!(app.register(None::<&gio::Cancellable>).is_ok());
    let window = Window::new(&app);

    // no state yet: no banner, the first section
    assert_eq!(window.banner_words(), None);
    assert_eq!(window.page().0, "devices");

    // each state the daemon can be in has its banner, and Connected none
    for state in [
        State::Connecting,
        State::NotRunning,
        State::NotInstalled,
        State::Incompatible("no".into()),
        State::ReadsDenied,
        State::Error(String::new()),
        State::Error("refused".into()),
    ] {
        window.handle(&Event::Connection(state.clone()));
        let words = window.banner_words();
        assert!(words.is_some_and(|words| !words.is_empty()), "{state:?}");
    }
    window.handle(&Event::Connection(State::Connected { devices: vec![] }));
    assert_eq!(window.banner_words(), None);

    // a guide page for each state that has one, in place of the sections that read the daemon
    for guide in [
        Guide::NotInstalled,
        Guide::NotRunning,
        Guide::Incompatible,
        Guide::ReadsDenied,
    ] {
        window.handle(&Event::Guide(guide));
        let (page, title) = window.page();
        assert_eq!(page, "guide", "{guide:?}");
        assert!(!title.is_empty(), "{guide:?}");
    }
    window.choose(2);
    assert_eq!(
        window.page().0,
        "presets",
        "Presets stays open beside a guide page"
    );
    window.choose(1);
    assert_eq!(window.page().0, "guide");
    window.handle(&Event::Guide(Guide::Checking));
    assert_eq!(window.page().0, "checking");
    window.handle(&Event::Guide(Guide::None));
    assert_eq!(window.page().0, "rules");

    let about = crate::about_dialog();
    assert!(!about.comments().is_empty());
}
