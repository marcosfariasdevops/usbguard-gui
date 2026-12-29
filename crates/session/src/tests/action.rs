//! The actions of the desktop file and the status of the app that runs in the background
//! (ADR 0033), through a running session with a fake desktop: an action changes the state with the
//! window closed, one the app was started for waits for the state, and one that cannot be done
//! says so in a notification.

use std::time::Duration;

use usbguard_gui_core::connection::State;
use usbguard_gui_core::connection::fake::{FakeBus, Fault};
use usbguard_gui_core::daemon::{Daemon, DeviceTarget, Parameter};
use usbguard_gui_core::desktop::Note;
use usbguard_gui_core::protection::{self, Protection, Wanted};
use usbguard_gui_core::text::Message;

use super::{Frontend, bus_with_helper};
use crate::desktop::fake::{FakeDesktop, Shown};
use crate::desktop::{Action, Claim, Heard};
use crate::start::{Arguments, StartUp, begin};
use crate::{Event, Identity, Launch, Order};

/// The outcomes of the changes of the protection state the frontend was told of.
fn changes(ui: &Frontend) -> Vec<&Event> {
    ui.seen
        .iter()
        .filter(|event| matches!(event, Event::Protected { .. }))
        .collect()
}

/// What the window was ordered to say in passing.
fn said(ui: &Frontend) -> Vec<&Message> {
    ui.seen
        .iter()
        .filter_map(|event| match event {
            Event::Window(Order::Say(message)) => Some(message),
            _ => None,
        })
        .collect()
}

const IDENTITY: Identity = Identity {
    app_id: "org.example.App",
    binary: "example-app",
    dir_name: "example-app",
};

/// A frontend that runs in the background without a status icon, as the GNOME one does.
fn without_icon(bus: &FakeBus, desktop: &FakeDesktop, action: Option<Action>) -> Frontend {
    Frontend::launch(
        bus,
        desktop.desktop(false),
        None,
        Launch {
            without_icon: true,
            action,
            ..Launch::default()
        },
    )
}

fn state(ui: &mut Frontend, wanted: Protection) {
    ui.protection(&format!("{wanted:?}"), |view| view.shown == Some(wanted));
}

/// The notifications `key` the fake desktop showed.
fn notes(desktop: &FakeDesktop, key: &str) -> Vec<Note> {
    desktop
        .shown()
        .into_iter()
        .filter_map(|shown| match shown {
            Shown::Notification(shown, note) if shown == key => Some(note),
            _ => None,
        })
        .collect()
}

#[test]
fn an_action_changes_the_state_with_the_window_closed_and_raises_nothing() {
    let bus = bus_with_helper();
    let desktop = FakeDesktop::default();
    let mut ui = without_icon(&bus, &desktop, None);
    ui.connected();
    state(&mut ui, Protection::Protected);
    ui.session.window_closed();
    ui.until("hide on close", |event| {
        (*event == Event::Window(Order::Hide)).then_some(())
    });
    ui.mark();

    desktop.hear(Heard::Action(Action::Lock));
    state(&mut ui, Protection::Locked);
    desktop.hear(Heard::Action(Action::Pause));
    let view = ui.protection("Paused", |view| view.shown == Some(Protection::Paused));
    assert_eq!(view.paused_left, Some(15 * 60), "Pause is for 15 minutes");
    desktop.hear(Heard::Action(Action::Protect));
    state(&mut ui, Protection::Protected);

    let orders: Vec<&Event> = ui.seen[ui.since..]
        .iter()
        .filter(|event| matches!(event, Event::Window(_)))
        .collect();
    assert!(orders.is_empty(), "the window stays closed: {orders:?}");
    assert_eq!(notes(&desktop, "action"), [], "nothing failed");
}

#[test]
fn an_app_started_for_an_action_does_it_once_the_state_is_known() {
    let bus = bus_with_helper();
    let desktop = FakeDesktop::default();
    let mut ui = without_icon(&bus, &desktop, Some(Action::Lock));
    let done = ui.until("Locked asked for", |event| match event {
        Event::Protected { wanted, outcome } => Some((*wanted, outcome.clone())),
        _ => None,
    });
    assert_eq!(done, (Wanted::Locked, protection::Outcome::Done));
    state(&mut ui, Protection::Locked);
    // asked for after the state was known: the first state the frontend saw is the one before
    let first = ui.seen.iter().find_map(|event| match event {
        Event::Protection(view) => view.shown,
        _ => None,
    });
    assert_eq!(first, Some(Protection::Protected));
    // a launch for an action is a launch: with no app running, its window shows as well
    assert!(
        ui.seen.contains(&Event::Window(Order::Show)),
        "the window shows: {:#?}",
        ui.seen
    );
}

#[test]
fn pause_where_paused_is_not_offered_changes_nothing_and_says_why() {
    // no Helper: Paused cannot be offered, and a desktop file cannot leave the action out
    let bus = FakeBus::new(true, true);
    let desktop = FakeDesktop::default();
    let mut ui = without_icon(&bus, &desktop, None);
    ui.connected();
    state(&mut ui, Protection::Protected);
    ui.until("no helper state", |event| {
        (*event == Event::Helper(None)).then_some(())
    });
    desktop.hear(Heard::Action(Action::Pause));
    refused(
        &mut ui,
        &desktop,
        "Paused needs the USBGuard GUI helper on a system with systemd.",
    );
    assert_eq!(bus_state(&mut ui), Some(Protection::Protected));
}

/// The action just asked for changed nothing: one notification says `why`, and no change was
/// tried, so the frontend is told of no outcome.
fn refused(ui: &mut Frontend, desktop: &FakeDesktop, why: &str) {
    ui.settle("the notification", || !notes(desktop, "action").is_empty());
    assert_eq!(
        notes(desktop, "action"),
        [Note {
            title: "Protection not changed".to_owned(),
            body: why.to_owned(),
            icon: "dialog-warning".to_owned(),
            actions: Vec::new(),
            urgent: false,
        }]
    );
    ui.run_for(Duration::from_millis(50));
    let tried: Vec<&Event> = ui.seen[ui.since..]
        .iter()
        .filter(|event| matches!(event, Event::Protected { .. }))
        .collect();
    assert!(tried.is_empty(), "{tried:?}");
}

#[test]
fn pause_while_paused_asks_for_nothing_and_says_why() {
    let bus = bus_with_helper();
    let desktop = FakeDesktop::default();
    let mut ui = without_icon(&bus, &desktop, None);
    ui.connected();
    state(&mut ui, Protection::Protected);
    ui.session.pause(5);
    let before = ui.protection("Paused", |view| view.shown == Some(Protection::Paused));
    ui.run_for(Duration::from_millis(50));
    ui.mark();
    desktop.hear(Heard::Action(Action::Pause));
    refused(&mut ui, &desktop, "Protection is Paused already.");
    assert_eq!(bus_state(&mut ui), Some(Protection::Paused));
    // the time it has left is the one it had: not started again for 15 minutes
    let left = ui.seen.iter().rev().find_map(|event| match event {
        Event::Protection(view) => view.paused_left,
        _ => None,
    });
    assert_eq!(left, before.paused_left);
}

/// A session on a daemon whose baseline allows unknown devices, an administrator's own: Custom.
fn custom(desktop: &FakeDesktop) -> Frontend {
    let bus = bus_with_helper();
    futures_executor::block_on(
        bus.fake
            .set_parameter(Parameter::ImplicitPolicyTarget(DeviceTarget::Allow)),
    )
    .unwrap();
    let mut ui = without_icon(&bus, desktop, None);
    ui.connected();
    state(&mut ui, Protection::Custom);
    ui.run_for(Duration::from_millis(50));
    ui.mark();
    ui
}

#[test]
fn pause_in_custom_asks_for_nothing_and_says_why() {
    let desktop = FakeDesktop::default();
    let mut ui = custom(&desktop);
    desktop.hear(Heard::Action(Action::Pause));
    refused(
        &mut ui,
        &desktop,
        "Paused is not offered while the protection state is Custom.",
    );
    assert_eq!(bus_state(&mut ui), Some(Protection::Custom));
}

#[test]
fn protect_with_a_baseline_that_allows_unknown_devices_changes_nothing_and_says_why() {
    let desktop = FakeDesktop::default();
    let mut ui = custom(&desktop);
    desktop.hear(Heard::Action(Action::Protect));
    refused(
        &mut ui,
        &desktop,
        "USBGuard is set up to allow unknown devices, so there is no Protected state to turn back to",
    );
    assert_eq!(bus_state(&mut ui), Some(Protection::Custom));
}

/// The protection state the frontend last saw.
fn bus_state(ui: &mut Frontend) -> Option<Protection> {
    ui.seen.iter().rev().find_map(|event| match event {
        Event::Protection(view) => view.shown,
        _ => None,
    })
}

#[test]
fn an_action_without_the_daemon_changes_nothing_and_says_why() {
    let bus = FakeBus::new(false, false);
    let desktop = FakeDesktop::default();
    let mut ui = without_icon(&bus, &desktop, Some(Action::Lock));
    ui.settle("the notification", || !notes(&desktop, "action").is_empty());
    let said = notes(&desktop, "action");
    assert_eq!(said.len(), 1);
    assert_eq!(said[0].title, "Protection not changed");
    assert_eq!(said[0].body, "The app cannot reach the USBGuard service.");
    // no call was made, so there is no outcome, and a window that is not on screen says nothing
    ui.run_for(Duration::from_millis(50));
    assert!(changes(&ui).is_empty(), "{:?}", changes(&ui));
    assert!(self::said(&ui).is_empty(), "{:?}", self::said(&ui));
}

#[test]
fn an_action_that_is_not_tried_is_said_in_a_window_that_is_on_screen() {
    let bus = FakeBus::new(false, false);
    let desktop = FakeDesktop::default();
    let mut ui = without_icon(&bus, &desktop, None);
    ui.until("the daemon not reached", |event| match event {
        Event::Connection(State::Connecting) => None,
        Event::Connection(_) => Some(()),
        _ => None,
    });
    ui.session.window_shown(true);
    desktop.hear(Heard::Action(Action::Lock));
    ui.until("the reason in the window", |event| {
        (*event == Event::Window(Order::Say(Message::ProtectionNotConnectedHint))).then_some(())
    });
    ui.settle("the notification", || !notes(&desktop, "action").is_empty());
    ui.run_for(Duration::from_millis(50));
    assert_eq!(notes(&desktop, "action").len(), 1);
    assert!(changes(&ui).is_empty(), "{:?}", changes(&ui));
}

#[test]
fn an_action_that_waited_too_long_for_the_state_is_not_done_and_says_so() {
    // the bus never says whether the service runs: the state stays unknown
    let bus = bus_with_helper();
    bus.bus().fault = Fault::Hangs;
    let desktop = FakeDesktop::default();
    let launch = Launch {
        without_icon: true,
        action: Some(Action::Lock),
        ..Launch::default()
    };
    let wait = Duration::from_millis(50);
    let mut ui = Frontend::launch_acting(&bus, desktop.desktop(false), launch, wait);
    ui.settle("the notification", || !notes(&desktop, "action").is_empty());
    let said = notes(&desktop, "action");
    assert_eq!(said.len(), 1);
    assert_eq!(said[0].title, "Protection not changed");
    assert_eq!(said[0].body, "The app cannot reach the USBGuard service.");
    // given up, not kept for later: the service answers now, and nothing is locked
    bus.bus().fault = Fault::None;
    ui.run_for(Duration::from_millis(100));
    assert!(changes(&ui).is_empty(), "{:?}", changes(&ui));
    assert_eq!(notes(&desktop, "action").len(), 1);
}

#[test]
fn a_launch_for_an_action_hands_it_to_the_app_that_runs_or_keeps_it_for_itself() {
    let arguments = Arguments::read(["--action=pause"]);
    let desktop = FakeDesktop::default();
    desktop.set_claim(Claim::Raised);
    let up = begin(&IDENTITY, desktop.desktop(false), arguments, None, true);
    assert_eq!(up.exit_code(), Some(0), "the app that runs does it");
    assert_eq!(desktop.claimed_for(), [Some(Action::Pause)]);

    desktop.set_claim(Claim::First);
    let up = begin(&IDENTITY, desktop.desktop(false), arguments, None, true);
    let StartUp::Run(run) = up else {
        panic!("the first app does not run");
    };
    assert_eq!(run.launch.action, Some(Action::Pause));
}

#[test]
fn the_app_that_runs_in_the_background_shows_the_state_as_its_status() {
    let bus = bus_with_helper();
    let desktop = FakeDesktop::default();
    let mut ui = without_icon(&bus, &desktop, None);
    ui.connected();
    state(&mut ui, Protection::Protected);
    ui.session.protect(Wanted::Locked, false);
    state(&mut ui, Protection::Locked);
    ui.settle("the status", || {
        desktop.statuses() == ["Not connected", "Protected", "Locked"]
    });
    ui.session.pause(5);
    state(&mut ui, Protection::Paused);
    ui.settle("the status", || {
        desktop.statuses().last().map(String::as_str) == Some("Paused")
    });
    // the time Paused has left is not in it, so a tick shows nothing new
    let shown = desktop.statuses().len();
    ui.run_for(Duration::from_millis(100));
    assert_eq!(desktop.statuses().len(), shown);
}

#[test]
fn an_app_that_only_shows_its_window_shows_no_status() {
    let bus = bus_with_helper();
    let desktop = FakeDesktop::default();
    let mut ui = Frontend::launch(
        &bus,
        desktop.desktop(true),
        None,
        Launch {
            queued: true,
            ..Launch::default()
        },
    );
    ui.connected();
    state(&mut ui, Protection::Protected);
    ui.run_for(Duration::from_millis(100));
    assert_eq!(desktop.statuses(), Vec::<String>::new());

    // the app that ran in the background quit: this one is listed now, with the state
    desktop.hear(Heard::BackgroundAcquired);
    ui.settle("the status", || desktop.statuses() == ["Protected"]);
}

#[test]
fn the_logout_choice_reaches_the_helper_without_a_countdown() {
    let bus = bus_with_helper();
    let desktop = FakeDesktop::default();
    let mut ui = without_icon(&bus, &desktop, None);
    ui.connected();
    state(&mut ui, Protection::Protected);

    ui.session.pause(protection::PAUSE_UNTIL_LOGOUT);
    let view = ui.protection("Paused until logout", |view| view.pause_until_logout);
    assert_eq!(view.shown, Some(Protection::Paused));
    assert_eq!(view.paused_left, None);
    assert_eq!(view.left(), Some(Message::PauseLogoutStatus));

    desktop.hear(Heard::Action(Action::Protect));
    state(&mut ui, Protection::Protected);
}
