//! A frontend with no status icon, as the GNOME one starts (ADR 0030): closing the window keeps the app running, a device
//! blocked and a change of the state are told by notifications, and Quit asks first and then quits.

use std::sync::Arc;

use usbguard_gui_core::connection::State;
use usbguard_gui_core::daemon::PluggedDevice;
use usbguard_gui_core::protection::Protection;
use usbguard_gui_session::fake::{FakeStore, Shown};
use usbguard_gui_session::{Event, QuitReason};

use crate::common::{Frontend, Home, bus};

/// The key of the notification that tells a change of the state when no status icon shows it (the session's own).
const STATE_KEY: &str = "protection";

#[test]
fn a_frontend_with_no_status_icon_closes_notifies_and_quits() {
    let bus = bus(true, &[]);
    let home = Home::new();
    let mut app = Frontend::start_without_icon(&home, &bus, Arc::new(FakeStore::default()));
    app.until("the connected state", |event| {
        matches!(event, Event::Connection(State::Connected { .. })).then_some(())
    });
    app.until("Protected", |event| match event {
        Event::Protection(view) if view.shown == Some(Protection::Protected) => Some(()),
        _ => None,
    });

    // the window closed: with no icon the app still keeps running
    app.ui.mark();
    app.ui.close_window();
    app.until("the window to hide", |event| match event {
        Event::Window(order) => Some(order.clone()),
        _ => None,
    });
    assert!(!app.ui.window().shown);
    assert_eq!(app.ui.window().exit, None, "the app keeps running");

    // a device blocked is told by a notification, and so is a change of the state, which an icon would show
    let from = app.desktop.shown().len();
    app.ui.mark();
    let stick = bus.fake.plug(PluggedDevice::new(0x0781, 0x5567, "Cruzer"));
    app.until("the device blocked", |event| match event {
        Event::DeviceBlocked { handle, .. } if *handle == stick => Some(()),
        _ => None,
    });
    app.shown(from, |shown| matches!(shown, Shown::Notification(..)));
    let from = app.desktop.shown().len();
    app.ui.session().pause(15);
    app.until("Paused", |event| match event {
        Event::Protection(view) if view.shown == Some(Protection::Paused) => Some(()),
        _ => None,
    });
    app.shown(
        from,
        |shown| matches!(shown, Shown::Notification(key, _) if key == STATE_KEY),
    );

    // Quit asks first, then quits
    app.ui.mark();
    app.ui.session().quit();
    app.until("the Quit question", |event| {
        matches!(event, Event::Window(_)).then_some(())
    });
    assert_eq!(
        app.ui.window().asks_quit,
        Some(QuitReason {
            pause_until_logout: false,
            paused_minutes: Some(15),
            background: true,
        })
    );
    app.ui.mark();
    app.ui.confirm_quit();
    app.until("the order to quit", |event| {
        matches!(event, Event::Window(_)).then_some(())
    });
    assert_eq!(app.ui.window().exit, Some(0));
}

#[test]
fn with_a_status_icon_a_change_of_the_state_is_not_a_notification() {
    let bus = bus(true, &[]);
    let home = Home::new();
    let mut app = Frontend::start(&home, &bus, Arc::new(FakeStore::default()));
    app.until("Protected", |event| match event {
        Event::Protection(view) if view.shown == Some(Protection::Protected) => Some(()),
        _ => None,
    });
    app.ui.session().pause(15);
    app.until("Paused to be done", |event| {
        matches!(event, Event::Protected { .. }).then_some(())
    });
    assert!(
        !app.desktop
            .shown()
            .iter()
            .any(|shown| matches!(shown, Shown::Notification(key, _) if key == STATE_KEY)),
        "the icon shows the state: {:#?}",
        app.desktop.shown()
    );
}
