//! The start, close and quit rules through a running session, with no toolkit (ADR 0008, ADR 0009,
//! ADR 0024, ADR 0025): what the session tells the frontend to do with its window, and the one
//! background part per user session, with a fake desktop and a fake background name.

use std::time::Duration;

use usbguard_gui_core::connection::fake::FakeBus;
use usbguard_gui_core::daemon::{Daemon, DeviceTarget, PluggedDevice};
use usbguard_gui_core::devices::{Action, Outcome};
use usbguard_gui_core::protection::{self, Protection, Wanted};

use super::{Frontend, bus_with_helper};
use crate::desktop::fake::{FakeDesktop, Part, Shown};
use crate::desktop::{Claim, Heard, Hold};
use crate::start::{Arguments, StartUp, begin};
use crate::{Event, Identity, Launch, Order, QuitReason};

const IDENTITY: Identity = Identity {
    app_id: "org.example.App",
    binary: "example-app",
    dir_name: "example-app",
};

const fn arguments(autostart: bool) -> Arguments {
    Arguments {
        verbose: false,
        autostart,
        action: None,
    }
}

/// The orders the session gave since the last mark, in order.
pub(super) fn orders(ui: &Frontend) -> Vec<Order> {
    ui.seen[ui.since..]
        .iter()
        .filter_map(|event| match event {
            Event::Window(order) => Some(order.clone()),
            _ => None,
        })
        .collect()
}

pub(super) fn order(ui: &mut Frontend, what: &str) -> Order {
    ui.until(what, |event| match event {
        Event::Window(order) => Some(order.clone()),
        _ => None,
    })
}

/// A session started as `launch` on the fake desktop, with a status icon part.
fn started(bus: &FakeBus, desktop: &FakeDesktop, launch: Launch) -> Frontend {
    Frontend::launch(bus, desktop.desktop(true), None, launch)
}

#[test]
fn launched_from_the_menu_the_window_shows() {
    let bus = bus_with_helper();
    let desktop = FakeDesktop::default();
    let mut ui = started(&bus, &desktop, Launch::default());
    assert_eq!(order(&mut ui, "the window to show"), Order::Show);
}

#[test]
fn autostarted_with_no_status_icon_shows_the_window_after_the_wait() {
    let bus = bus_with_helper();
    let desktop = FakeDesktop::default();
    // no settings file: the defaults, start minimized on
    let launch = Launch {
        autostarted: true,
        ..Launch::default()
    };
    // the wait is long: nothing shows while a status icon may still come
    let mut ui = started(&bus, &desktop, launch);
    ui.run_for(Duration::from_millis(100));
    assert_eq!(orders(&ui), [], "shown before the wait was over");
    drop(ui);
    // the wait is short: it ends, and the window shows
    let mut ui = Frontend::launch_waiting(
        &bus,
        desktop.desktop(true),
        None,
        launch,
        Duration::from_millis(50),
    );
    assert_eq!(order(&mut ui, "the window after the wait"), Order::Show);
    assert_eq!(crate::ICON_WAIT, Duration::from_secs(5));
}

#[test]
fn autostarted_with_a_status_icon_stays_out_of_sight() {
    let bus = bus_with_helper();
    let desktop = FakeDesktop::default();
    let launch = Launch {
        autostarted: true,
        ..Launch::default()
    };
    let mut ui = started(&bus, &desktop, launch);
    desktop.hear(Heard::StatusIconShown(true));
    ui.run_for(Duration::from_millis(100));
    assert_eq!(orders(&ui), []);
}

#[test]
fn closing_the_window_hides_it_with_a_status_icon_and_quits_without_one() {
    let bus = bus_with_helper();
    let desktop = FakeDesktop::default();
    let mut ui = started(&bus, &desktop, Launch::default());
    order(&mut ui, "the window to show");

    ui.mark();
    ui.session.window_closed();
    assert_eq!(order(&mut ui, "quit on close"), Order::Quit { code: 0 });

    ui.mark();
    desktop.hear(Heard::StatusIconShown(true));
    ui.until("the status icon", |event| {
        (*event == Event::StatusIcon(true)).then_some(())
    });
    ui.session.window_closed();
    assert_eq!(order(&mut ui, "hide on close"), Order::Hide);

    // the panel went away
    ui.mark();
    desktop.hear(Heard::StatusIconShown(false));
    ui.until("no status icon", |event| {
        (*event == Event::StatusIcon(false)).then_some(())
    });
    ui.session.window_closed();
    assert_eq!(order(&mut ui, "quit on close"), Order::Quit { code: 0 });
}

#[test]
fn closing_the_window_of_a_frontend_that_runs_in_the_background_without_an_icon_hides_it() {
    let bus = bus_with_helper();
    let desktop = FakeDesktop::default();
    let launch = Launch {
        without_icon: true,
        ..Launch::default()
    };
    let mut ui = Frontend::launch(&bus, desktop.desktop(false), None, launch);
    order(&mut ui, "the window to show");
    ui.mark();
    ui.session.window_closed();
    assert_eq!(order(&mut ui, "hide on close"), Order::Hide);
}

#[test]
fn quit_while_paused_says_how_long_it_has_left_and_leaves_it_to_the_helper() {
    let bus = bus_with_helper();
    let desktop = FakeDesktop::default();
    let mut ui = started(&bus, &desktop, Launch::default());
    ui.connected();
    ui.mark();
    ui.session.quit();
    assert_eq!(
        order(&mut ui, "the question"),
        Order::ConfirmQuit(QuitReason {
            pause_until_logout: false,
            paused_minutes: None,
            background: true,
        })
    );

    ui.session.pause(15);
    ui.protection("Paused", |view| view.paused_left == Some(15 * 60));
    ui.mark();
    ui.session.quit();
    assert_eq!(
        order(&mut ui, "the question"),
        Order::ConfirmQuit(QuitReason {
            pause_until_logout: false,
            paused_minutes: Some(15),
            background: true,
        })
    );
    ui.mark();
    ui.session.quit_confirmed();
    assert_eq!(order(&mut ui, "quit"), Order::Quit { code: 0 });
    // Quit does not end Paused: the Helper does at its deadline (ADR 0025)
    let later = ui.run_for(Duration::from_millis(200));
    assert!(
        !later
            .iter()
            .any(|event| matches!(event, Event::PausedEnded { .. } | Event::Protected { .. })),
        "{later:#?}"
    );
    assert_eq!(ui.implicit(), DeviceTarget::Allow);
}

#[test]
fn a_lock_out_question_shows_the_window_first() {
    let bus = FakeBus::new(true, true);
    bus.bus().helper = Some(true);
    // the only keyboard, and it is USB
    let keyboard = bus
        .fake
        .plug(PluggedDevice::new(0x046d, 0xc31c, "Keyboard"));
    futures_executor::block_on(
        bus.fake
            .apply_device_policy(keyboard, DeviceTarget::Allow, false),
    )
    .unwrap();
    let desktop = FakeDesktop::default();
    let mut ui = started(&bus, &desktop, Launch::default());
    ui.connected();
    ui.protection("Protected", |view| {
        view.shown == Some(Protection::Protected)
    });

    // Block from a notification, with the window hidden
    ui.mark();
    ui.session.act(keyboard, Action::Block);
    let outcome = ui.until("the question", |event| match event {
        Event::DeviceFinished { outcome, .. } => Some(outcome.clone()),
        _ => None,
    });
    assert!(
        matches!(outcome, Outcome::NeedsConfirmation { .. }),
        "{outcome:?}"
    );
    assert_eq!(orders(&ui), [Order::Show]);

    // Locked from the status icon
    ui.mark();
    ui.session.protect(Wanted::Locked, false);
    let outcome = ui.until("the question", |event| match event {
        Event::Protected { outcome, .. } => Some(outcome.clone()),
        _ => None,
    });
    assert!(
        matches!(outcome, protection::Outcome::NeedsConfirmation { .. }),
        "{outcome:?}"
    );
    assert_eq!(orders(&ui), [Order::Show]);
}

#[test]
fn a_second_launch_raises_the_first_or_fails_and_a_lone_one_runs() {
    let desktop = FakeDesktop::default();
    desktop.set_claim(Claim::Raised);
    let up = begin(
        &IDENTITY,
        desktop.desktop(true),
        arguments(false),
        None,
        false,
    );
    assert!(matches!(up, StartUp::AlreadyRunning));
    assert_eq!(up.exit_code(), Some(0));
    desktop.set_claim(Claim::Unanswered);
    let up = begin(
        &IDENTITY,
        desktop.desktop(true),
        arguments(false),
        None,
        false,
    );
    assert_eq!(up.exit_code(), Some(1));
    desktop.set_claim(Claim::Alone);
    desktop.set_hold(Hold::Alone);
    let up = begin(
        &IDENTITY,
        desktop.desktop(true),
        arguments(true),
        None,
        true,
    );
    let StartUp::Run(run) = up else {
        panic!("a lone app does not run");
    };
    assert_eq!(
        run.launch,
        Launch {
            autostarted: true,
            queued: false,
            without_icon: true,
            action: None,
        }
    );
}

#[test]
fn an_autostart_while_another_app_runs_in_the_background_exits_with_code_0() {
    let desktop = FakeDesktop::default();
    desktop.set_hold(Hold::Queued);
    let up = begin(
        &IDENTITY,
        desktop.desktop(true),
        arguments(true),
        None,
        false,
    );
    assert!(matches!(up, StartUp::AlreadyRunning));
    assert_eq!(up.exit_code(), Some(0));
}

#[test]
fn an_app_that_does_not_run_the_background_part_does_not_offer_the_screen_lock() {
    let desktop = FakeDesktop::default();
    desktop.set_hold(Hold::Queued);
    let StartUp::Run(run) = begin(
        &IDENTITY,
        desktop.desktop(true),
        arguments(false),
        None,
        false,
    ) else {
        panic!("a launch from the menu does not run");
    };
    let bus = bus_with_helper();
    let mut ui = Frontend::launch(&bus, run.desktop, None, run.launch);
    ui.until("the setting unavailable", |event| match event {
        Event::Settings(view) if !view.screen_lock_available => Some(()),
        _ => None,
    });
    // and offered once this app takes over the part
    desktop.hear(Heard::BackgroundAcquired);
    ui.until("the setting available", |event| match event {
        Event::Settings(view) if view.screen_lock_available => Some(()),
        _ => None,
    });
}

#[test]
fn a_start_while_another_app_runs_in_the_background_shows_the_window_only_and_takes_over_later() {
    let desktop = FakeDesktop::default();
    desktop.set_hold(Hold::Queued);
    let StartUp::Run(run) = begin(
        &IDENTITY,
        desktop.desktop(true),
        arguments(false),
        None,
        false,
    ) else {
        panic!("a launch from the menu does not run");
    };
    assert!(run.launch.queued);
    let bus = bus_with_helper();
    let mut ui = Frontend::launch(&bus, run.desktop, None, run.launch);
    assert_eq!(order(&mut ui, "the window to show"), Order::Show);

    // the window only: no status icon, no notifications, no screen lock, and closing quits
    assert!(!desktop.started(Part::StatusIcon));
    assert!(!desktop.started(Part::Notifications));
    assert!(!desktop.started(Part::ScreenLock));
    assert!(desktop.started(Part::Instance));
    ui.connected();
    let _stick = bus.fake.plug(PluggedDevice::new(0x0781, 0x5567, "Cruzer"));
    ui.until("the device blocked", |event| {
        matches!(event, Event::DeviceBlocked { .. }).then_some(())
    });
    ui.mark();
    ui.session.window_closed();
    assert_eq!(order(&mut ui, "quit on close"), Order::Quit { code: 0 });
    assert_eq!(desktop.shown(), []);
    // Quit does not say the notifications stop: the app in the background sends them
    ui.mark();
    ui.session.quit();
    assert_eq!(
        order(&mut ui, "the question"),
        Order::ConfirmQuit(QuitReason {
            pause_until_logout: false,
            paused_minutes: None,
            background: false,
        })
    );

    // the app that ran in the background quits, and the bus gives this one the name
    ui.mark();
    desktop.hear(Heard::BackgroundAcquired);
    ui.until("the background part", |event| {
        (*event == Event::Background).then_some(())
    });
    assert!(desktop.started(Part::StatusIcon));
    assert!(desktop.started(Part::Notifications));
    assert!(desktop.started(Part::ScreenLock));
    // the icon shows the state now, not a blank one
    ui.settle("the status icon", || !desktop.shown().is_empty());
    assert!(matches!(
        desktop.shown().as_slice(),
        [Shown::StatusIcon(look, _)] if look.title == "USBGuard GUI: Protected"
    ));
    desktop.hear(Heard::StatusIconShown(true));
    ui.until("the status icon", |event| {
        (*event == Event::StatusIcon(true)).then_some(())
    });
    ui.session.window_closed();
    assert_eq!(order(&mut ui, "hide on close"), Order::Hide);
    let stick = bus.fake.plug(PluggedDevice::new(0x0781, 0x5568, "Ultra"));
    let key = format!("device-{}", stick.0);
    ui.settle(
        "the device notification",
        || matches!(desktop.shown().last(), Some(Shown::Notification(shown, _)) if *shown == key),
    );
}

#[test]
fn start_up_reads_verbose_and_autostart_and_leaves_the_rest() {
    assert_eq!(
        Arguments::read(["--autostart", "--verbose", "--other"]),
        Arguments {
            verbose: true,
            autostart: true,
            action: None,
        }
    );
    assert_eq!(
        Arguments::read(["--action=lock"]).action,
        Some(crate::desktop::Action::Lock)
    );
    assert_eq!(Arguments::read(["--action=erase"]).action, None);
    assert_eq!(Arguments::read(["file"]), arguments(false));
}
