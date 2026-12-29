//! The headless frontend drives the session against the fake daemon, the fake Helper and the fake
//! desktop (ADR 0024), the way a frontend does. The first scenario runs from start-up to Quit:
//! connecting, a device plugged in and blocked, Allow, a preset applied, an action of the desktop
//! file with the status the desktop lists the app with, Paused, the window closed
//! while a status icon is shown, and Quit. One module for each area beside it: the ports, the rule
//! editor, the presets with and without the Helper, the first run, the Rules page's status and the Settings. A gap a new
//! frontend finds in the session's contract is added here.
//!
//! The scenario calls every command of the session's that a frontend with a toolkit calls:
//! `scripts/check/boundary.sh` fails on one that no step here does. Beside the areas above: the library of presets
//! (`library`), the active preset against the live rules (`active`), the window's own controls (`window`) and the
//! page of an interrupted change whose record cannot be read (`interrupted`). A frontend with no status icon, as the
//! GNOME one starts, closes its window, notifies and quits in `without_icon`.

// why: the helpers below fail the test the way a #[test] does (clippy holds unwrap and panic to that)
#![cfg(test)]

mod active;
mod common;
mod editor;
mod first_run;
mod interrupted;
mod library;
mod ports;
mod presets;
mod questions;
mod rules;
mod settings;
mod window;
mod without_icon;

use std::sync::Arc;

use common::{Frontend, Home, bus};
use usbguard_gui_core::active::Status;
use usbguard_gui_core::connection::State;
use usbguard_gui_core::daemon::{DeviceTarget, PluggedDevice};
use usbguard_gui_core::devices::{Action, Outcome};
use usbguard_gui_core::presets::Busy;
use usbguard_gui_core::protection::{self, Protection, Wanted};
use usbguard_gui_core::text::{self, Message};
use usbguard_gui_session::desktop::{Action as DesktopAction, Heard};
use usbguard_gui_session::fake::{FakeBus, FakeStore, Shown};
use usbguard_gui_session::{DeviceHandle, Event, PresetsEvent, QuitReason, RulesOffer, StateIcon};

#[test]
fn a_headless_frontend_runs_the_session_from_start_to_quit() {
    let bus = bus(true, &[]);
    let store = Arc::new(FakeStore::with(&[(
        "saved-desk",
        "Desk",
        "allow id 046d:c31c\nallow id 0781:5567\n",
    )]));
    let home = Home::new();
    let mut app = Frontend::start(&home, &bus, store);

    let stick = connects_and_allows(&mut app, &bus);
    applies_a_preset(&mut app, stick);
    acts_from_the_desktop_file(&mut app);
    pauses(&mut app);
    closes_and_quits(&mut app);
}

/// Connects, sees a device plugged in and blocked (with a notification), and allows it.
fn connects_and_allows(app: &mut Frontend, bus: &FakeBus) -> DeviceHandle {
    app.until("the connected state", |event| {
        matches!(event, Event::Connection(State::Connected { .. })).then_some(())
    });
    app.until("Protected", |event| match event {
        Event::Protection(view) if view.shown == Some(Protection::Protected) => Some(()),
        _ => None,
    });

    app.ui.mark();
    let from = app.desktop.shown().len();
    let stick = bus.fake.plug(PluggedDevice::new(0x0781, 0x5567, "Cruzer"));
    app.until("the device blocked", |event| match event {
        Event::DeviceBlocked { handle, .. } if *handle == stick => Some(()),
        _ => None,
    });
    app.shown(from, |shown| matches!(shown, Shown::Notification(..)));

    app.ui.mark();
    app.ui.session().act(stick, Action::Allow);
    // one prompt at a time: while the request waits the Rules page offers no Delete, and says of itself that
    // nothing waits
    app.until("Delete to be off", |event| {
        (*event == Event::RulesBusy(RulesOffer::of(false, true))).then_some(())
    });
    let outcome = app.until("Allow to end", |event| match event {
        Event::DeviceFinished {
            handle, outcome, ..
        } if *handle == stick => Some(outcome.clone()),
        _ => None,
    });
    assert_eq!(outcome, Outcome::Done);
    app.until("Delete to be back", |event| {
        (*event == Event::RulesBusy(RulesOffer::default())).then_some(())
    });
    let row = app.until("the device allowed", |event| match event {
        Event::Devices { rows, .. } => rows
            .iter()
            .find(|row| row.handle == stick && row.state == DeviceTarget::Allow)
            .cloned(),
        _ => None,
    });
    // what its row offers now is core's: no Allow for a device allowed already, and nothing while a request waits
    let offer = row.offer(false);
    assert!(
        !offer.allow && offer.block && offer.allow_always,
        "{offer:?}"
    );
    assert!(offer.always_offered && !row.offer(true).block);
    stick
}

/// Applies a saved preset, which becomes the active one.
fn applies_a_preset(app: &mut Frontend, stick: DeviceHandle) {
    let saved = |event: &Event| match event {
        Event::Presets(PresetsEvent::Library(view))
            if view.can_apply && view.presets.is_saved("saved-desk") =>
        {
            Some(())
        }
        _ => None,
    };
    // the store may have been read before the last mark
    if !app.ui.seen().iter().any(|event| saved(event).is_some()) {
        app.until("the saved preset", saved);
    }
    app.ui.mark();
    app.ui.session().apply_preset("saved-desk".to_owned());
    let answer = app.until("the apply to end", |event| match event {
        Event::Presets(PresetsEvent::Applied { answer, .. }) => Some(answer.clone()),
        _ => None,
    });
    assert!(answer.is_done(), "{answer:?}");
    app.until("the preset active", |event| match event {
        Event::Presets(PresetsEvent::Active(view))
            if view.id.as_deref() == Some("saved-desk") && view.status == Status::Active =>
        {
            Some(())
        }
        _ => None,
    });
    // its row says it is the active one, in effect, so there is nothing to apply
    let view = app.library("the active preset in its row", |view| {
        view.row("saved-desk").is_some_and(|row| row.active) && view.busy != Some(Busy::Working)
    });
    let row = view.row("saved-desk").expect("the saved preset");
    assert!(!row.modified && !row.apply.enabled, "{row:?}");
    assert_eq!(view.modified, None);
    // the stick is still allowed, now by the preset's rule
    app.until("the stick in the rows", |event| match event {
        Event::Devices { rows, .. } => rows
            .iter()
            .any(|row| row.handle == stick && row.state == DeviceTarget::Allow)
            .then_some(()),
        _ => None,
    });
}

/// The launcher's Lock and Protect (ADR 0033) change the state without an order for the window,
/// and the desktop lists the app that runs in the background with the state as its status.
fn acts_from_the_desktop_file(app: &mut Frontend) {
    let state = |app: &mut Frontend, wanted: Protection| {
        app.until(&format!("{wanted:?}"), |event| match event {
            Event::Protection(view) if view.shown == Some(wanted) => Some(()),
            _ => None,
        });
    };
    app.ui.mark();
    let from = app.ui.seen().len();
    app.desktop.hear(Heard::Action(DesktopAction::Lock));
    state(app, Protection::Locked);
    app.desktop.hear(Heard::Action(DesktopAction::Protect));
    state(app, Protection::Protected);
    assert!(
        !app.ui.seen()[from..]
            .iter()
            .any(|event| matches!(event, Event::Window(_))),
        "an action orders nothing of the window"
    );
    let statuses = app.desktop.statuses();
    assert!(
        statuses.iter().any(|status| status == "Locked"),
        "{statuses:?}"
    );
}

/// The words of `message` with no adapter, as the headless frontend shows them.
fn said(message: &Message) -> String {
    text::show(message).text
}

/// Pauses protection for 15 minutes; the session shows the time left.
fn pauses(app: &mut Frontend) {
    app.ui.mark();
    app.ui.session().pause(15);
    let done = app.until("Paused to be done", |event| match event {
        Event::Protected { wanted, outcome } => Some((*wanted, outcome.clone())),
        _ => None,
    });
    assert_eq!(done, (Wanted::Paused, protection::Outcome::Done));
    let view = app.until("Paused with its time left", |event| match event {
        Event::Protection(view)
            if view.shown == Some(Protection::Paused) && view.paused_left == Some(15 * 60) =>
        {
            Some(view.clone())
        }
        _ => None,
    });
    // what a frontend shows of it is the session's: Paused is checked and not offered again, the headline names it,
    // and the banner offers the way back
    let offered = view
        .choices()
        .map(|choice| (choice.enabled, choice.checked));
    assert_eq!(offered, [(true, false), (true, false), (false, true)]);
    assert_eq!(view.headline(said).icon, StateIcon::Paused);
    // and no preset is applied until it ends: the session says so with the presets
    let presets = app.library("Apply shut while Paused", |view| !view.can_apply);
    assert_eq!(
        presets.row("saved-desk").and_then(|row| row.apply.hint),
        Some(usbguard_gui_core::presets::ApplyHint::EndPausedFirst)
    );
    assert_eq!(
        view.banner(said).map(|banner| banner.action),
        Some(true),
        "the banner offers Back to Protected"
    );
}

/// With a status icon shown, closing the window hides it and the app keeps running; Quit asks
/// first, saying Paused goes on, and then quits with code 0.
fn closes_and_quits(app: &mut Frontend) {
    app.ui.mark();
    app.desktop.hear(Heard::StatusIconShown(true));
    app.until("the status icon shown", |event| {
        (*event == Event::StatusIcon(true)).then_some(())
    });
    app.ui.close_window();
    app.until("the window to hide", |event| match event {
        Event::Window(order) => Some(order.clone()),
        _ => None,
    });
    assert!(!app.ui.window().shown);
    assert_eq!(app.ui.window().exit, None, "the app keeps running");

    app.ui.mark();
    app.ui.session().quit();
    app.until("the Quit question", |event| {
        matches!(event, Event::Window(_)).then_some(())
    });
    assert!(app.ui.window().shown, "the question shows the window");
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
