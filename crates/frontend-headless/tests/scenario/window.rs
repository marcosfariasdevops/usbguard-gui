//! What the window's own controls ask of the session: Retry on the connection's banner, a state chosen from the
//! menu with the lock-out question before Locked and the banner's way back, the rules listed when the window
//! gains focus, a device chosen from another page than the device list, and the activity cleared.

use std::sync::Arc;

use usbguard_gui_core::connection::State;
use usbguard_gui_core::daemon::{DeviceTarget, PluggedDevice};
use usbguard_gui_core::devices::Outcome;
use usbguard_gui_core::protection::{self, Protection, Wanted};
use usbguard_gui_core::text::{self, Message};
use usbguard_gui_session::fake::FakeStore;
use usbguard_gui_session::{
    Asking, DeviceAsk, DeviceChoice, Event, ProtectionView, Rules, connection_banner,
};

use crate::common::{Frontend, Home, bus};
use crate::questions::{asked, reply};

const KEYBOARD: &str = "allow id 046d:c31c";

/// The words of `message` with no adapter, as the headless frontend shows them.
fn said(message: &Message) -> String {
    text::show(message).text
}

fn connected(app: &mut Frontend) {
    app.until("the connected state", |event| {
        matches!(event, Event::Connection(State::Connected { .. })).then_some(())
    });
}

#[test]
fn retry_on_the_banner_connects_again_now() {
    let bus = bus(true, &[KEYBOARD]);
    let home = Home::new();
    let mut app = Frontend::start(&home, &bus, Arc::new(FakeStore::default()));
    connected(&mut app);

    // the daemon stops: the banner says so and offers Retry
    bus.bus().sleep_parks = true;
    app.ui.mark();
    bus.stop();
    let state = app.until("the daemon gone", |event| match event {
        Event::Connection(state) if !state.is_connected() => Some(state.clone()),
        _ => None,
    });
    let banner = connection_banner(&state).expect("a banner while not connected");
    assert!(banner.action, "{banner:?}");

    // it is back with no word on the bus, which is what the session would hear of it by
    bus.fake.start();
    bus.bus().running = true;

    // Retry looks now, and the banner goes
    app.ui.mark();
    app.ui.session().retry();
    let state = app.until("connected again", |event| match event {
        Event::Connection(state @ State::Connected { .. }) => Some(state.clone()),
        _ => None,
    });
    assert_eq!(connection_banner(&state), None);
}

/// Asks for the state `wanted` as the menu and the banner do, and waits for how it ended.
fn protect(app: &mut Frontend, wanted: Wanted) -> protection::Outcome {
    app.ui.mark();
    app.ui.session().protect(wanted, false);
    app.until("the change of state to end", |event| match event {
        Event::Protected {
            wanted: done,
            outcome,
        } if *done == wanted => Some(outcome.clone()),
        _ => None,
    })
}

fn state(app: &mut Frontend, wanted: Protection) -> ProtectionView {
    app.until(&format!("{wanted:?}"), |event| match event {
        Event::Protection(view) if view.shown == Some(wanted) => Some(view.clone()),
        _ => None,
    })
}

#[test]
fn locked_asks_before_it_stops_the_only_keyboard_and_the_banner_leads_back_to_protected() {
    // the keyboard on USB is the only one
    let bus = bus(true, &[KEYBOARD]);
    bus.bus().other_inputs = 0;
    let home = Home::new();
    let mut app = Frontend::start(&home, &bus, Arc::new(FakeStore::default()));
    let view = state(&mut app, Protection::Protected);
    assert_eq!(view.banner(said), None, "nothing to say while Protected");

    // Locked from the menu: nothing is changed, and the session asks its question, which names what would stop
    let outcome = protect(&mut app, Wanted::Locked);
    let protection::Outcome::NeedsConfirmation { names, .. } = outcome else {
        panic!("no question: {outcome:?}");
    };
    assert_eq!(names.len(), 1, "{names:?}");
    let (serial, question) = asked(&mut app, Asking::Lock);
    assert_eq!(question, Message::lock_lockout(&names));

    // the user confirms in the dialog: the session makes the change it held
    reply(&mut app, Asking::Lock, serial, true);
    let outcome = app.until("Locked", |event| match event {
        Event::Protected {
            wanted: Wanted::Locked,
            outcome,
        } => Some(outcome.clone()),
        _ => None,
    });
    assert_eq!(outcome, protection::Outcome::Done);
    let view = state(&mut app, Protection::Locked);
    let checked = view.choices().map(|choice| choice.checked);
    assert_eq!(checked, [false, true, false]);
    assert_eq!(
        view.banner(said).map(|banner| banner.action),
        Some(true),
        "the banner offers Back to Protected"
    );

    // Back to Protected on the banner
    assert_eq!(
        protect(&mut app, Wanted::Protected),
        protection::Outcome::Done
    );
    let view = state(&mut app, Protection::Protected);
    assert_eq!(view.banner(said), None);
}

#[test]
fn a_device_is_chosen_from_another_page_and_the_activity_is_cleared() {
    let bus = bus(true, &[KEYBOARD]);
    let home = Home::new();
    let mut app = Frontend::start(&home, &bus, Arc::new(FakeStore::default()));
    connected(&mut app);
    app.until("the rules listed", |event| {
        matches!(event, Event::Rules(Rules::Listed { .. })).then_some(())
    });

    // the window gains focus: the daemon has no signal for its rules, so the session lists them again
    app.ui.mark();
    app.ui.session().window_active(true);
    app.until("a listing on focus", |event| {
        matches!(event, Event::Rules(Rules::Listed { .. })).then_some(())
    });

    // a device is plugged in and blocked, which the activity keeps
    app.ui.mark();
    let stick = bus.fake.plug(PluggedDevice::new(0x0781, 0x5567, "Cruzer"));
    app.until("the device blocked", |event| match event {
        Event::DeviceBlocked { handle, .. } if *handle == stick => Some(()),
        _ => None,
    });
    let entry = app.until("its entry in the activity", |event| match event {
        Event::Activity(view) => view.entries.first().cloned(),
        _ => None,
    });
    // the line under what happened is core's: the port, then the time as the frontend writes it
    let line = said(&Message::activity_details(&entry.port, "10:00"));
    assert!(
        line.ends_with("10:00") && line.contains(&entry.port),
        "{line}"
    );

    // Allow always from another page: the session asks the window to put
    // the question for the device, and changes nothing yet
    app.ui.mark();
    app.ui
        .session()
        .choose_device(stick, DeviceChoice::AllowAlways);
    app.until("the question in the window", |event| {
        matches!(event, Event::Window(_)).then_some(())
    });
    assert_eq!(
        app.ui.window().device,
        Some((stick, DeviceAsk::AllowAlways))
    );

    // Allow from there: the window only keeps the device before the user, and the session allows it
    app.ui.mark();
    app.ui.session().choose_device(stick, DeviceChoice::Allow);
    let outcome = app.until("Allow to end", |event| match event {
        Event::DeviceFinished {
            handle, outcome, ..
        } if *handle == stick => Some(outcome.clone()),
        _ => None,
    });
    assert_eq!(outcome, Outcome::Done);
    assert_eq!(app.ui.window().device, Some((stick, DeviceAsk::Nothing)));
    app.until("the device allowed", |event| match event {
        Event::Devices { rows, .. } => rows
            .iter()
            .any(|row| row.handle == stick && row.state == DeviceTarget::Allow)
            .then_some(()),
        _ => None,
    });

    // the Activity page's Clear
    app.ui.mark();
    app.ui.session().clear_activity();
    app.until("the activity empty", |event| match event {
        Event::Activity(view) if view.entries.is_empty() => Some(()),
        _ => None,
    });
}
