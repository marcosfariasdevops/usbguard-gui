//! The windows, dialogs and pages, created under a display: a template child named in Rust and missing in its
//! Blueprint file fails here, not when a user opens it (ADR 0030). GTK runs on one thread, so this is one test.

use gtk::gio;
use gtk::prelude::*;
use usbguard_gui_core::activity::{self, Entry};
use usbguard_gui_core::connection::State;
use usbguard_gui_core::devices::{Action, Change, Kind, Link, Outcome, Row};
use usbguard_gui_core::guard::{Certainty, Lockout, When};
use usbguard_gui_core::policy::Scope;
use usbguard_gui_core::store::Problem;
use usbguard_gui_session::{
    ActivityView, DeviceAsk, DeviceHandle, DeviceTarget, Event, Guide, Order,
};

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

    devices_and_activity(&window);

    let about = crate::about_dialog();
    assert!(!about.comments().is_empty());
}

fn row(handle: u32, name: &str, state: DeviceTarget) -> Row {
    Row {
        handle: DeviceHandle(handle),
        name: name.into(),
        vendor: "Logitech, Inc.".into(),
        product: String::new(),
        id: "046d:c52b".into(),
        kinds: vec![Kind::Keyboard, Kind::Mouse],
        port: "1-2".into(),
        state,
        scope: Scope::AnyOfModel,
        input: true,
        unreadable: false,
        link: Link::Computer,
    }
}

/// The Devices page plays the session's changes in order and asks what it should; the Activity page lists the newest
/// first.
fn devices_and_activity(window: &Window) {
    let pages = window.pages();
    let keyboard = row(1, "Receiver", DeviceTarget::Allow);
    let stick = row(2, "", DeviceTarget::Block);
    window.handle(&Event::Devices {
        rows: vec![keyboard.clone(), stick.clone()],
        changes: vec![Change::Insert(0), Change::Insert(1)],
    });
    assert_eq!(pages.devices.titles(), ["Receiver", "046d:c52b"]);
    let mut renamed = keyboard.clone();
    renamed.name = "Unifying receiver".into();
    window.handle(&Event::Devices {
        rows: vec![renamed, stick.clone()],
        changes: vec![Change::Update(0)],
    });
    assert_eq!(pages.devices.titles(), ["Unifying receiver", "046d:c52b"]);

    window.handle(&Event::Busy(true));
    assert_eq!(pages.devices.open_state(), (true, false, false));
    window.handle(&Event::Busy(false));

    window.handle(&Event::Window(Order::ShowDevice {
        handle: DeviceHandle(2),
        ask: DeviceAsk::AllowAlways,
    }));
    assert_eq!(window.page().0, "devices");
    assert_eq!(pages.devices.open_state(), (false, true, false));
    window.handle(&Event::DeviceFinished {
        handle: DeviceHandle(1),
        action: Action::Block,
        outcome: Outcome::NeedsConfirmation {
            lockout: Lockout {
                certainty: Certainty::Certain,
                when: When::Now,
                devices: vec![],
            },
            names: vec!["Unifying receiver".into()],
        },
        row: Some(keyboard.clone()),
    });
    assert_eq!(pages.devices.open_state(), (false, true, true));
    // a device that goes takes its question with it; a lost connection takes them all
    window.handle(&Event::Devices {
        rows: vec![keyboard.clone()],
        changes: vec![Change::Remove(1)],
    });
    assert_eq!(pages.devices.open_state(), (false, false, true));
    window.handle(&Event::Connection(State::NotRunning));
    assert_eq!(pages.devices.open_state(), (false, false, false));
    window.handle(&Event::Devices {
        rows: vec![],
        changes: vec![Change::Remove(0)],
    });
    assert_eq!(pages.devices.titles(), Vec::<String>::new());

    let entry = |device: &str, event| Entry {
        time: 1_700_000_000,
        device: device.into(),
        port: "1-2".into(),
        event,
    };
    window.handle(&Event::Activity(ActivityView {
        entries: vec![
            entry("Old", activity::Event::PluggedBlocked),
            entry("", activity::Event::Allow),
        ],
        problem: Some(Problem::Unreadable("bad".into())),
        path: None,
    }));
    let (titles, problem) = pages.activity.titles();
    assert_eq!(titles.len(), 2);
    assert_eq!(titles[1], "Old", "newest first");
    assert!(problem);
}
