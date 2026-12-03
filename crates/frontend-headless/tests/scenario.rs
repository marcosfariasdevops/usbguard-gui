//! The headless frontend drives the session from start to quit against the fake daemon, the fake
//! Helper and the fake desktop (ADR 0024): start-up, connecting, a device plugged in and blocked,
//! Allow, a preset applied, Paused, the window closed while a status icon is shown, and Quit. A gap
//! a new frontend finds in the session's contract is added here.

// why: the helpers below fail the test the way a #[test] does (clippy holds unwrap and panic to that)
#![cfg(test)]

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use usbguard_gui_core::active::Status;
use usbguard_gui_core::connection::State;
use usbguard_gui_core::connection::fake::FakeBus;
use usbguard_gui_core::daemon::{DeviceTarget, PluggedDevice};
use usbguard_gui_core::devices::{Action, Outcome};
use usbguard_gui_core::protection::{self, Protection, Wanted};
use usbguard_gui_core::store::Dirs;
use usbguard_gui_headless::Headless;
use usbguard_gui_session::desktop::Heard;
use usbguard_gui_session::fake::{FakeDesktop, FakeStore, Shown, parts};
use usbguard_gui_session::{
    DeviceHandle, Event, Identity, PresetsEvent, QuitReason, StartUp, start_up,
};

const START: u64 = 1_800_000_000;
/// A guard against a hang, never the rule under test: far longer than a loaded machine needs.
const WAIT: Duration = Duration::from_secs(60);

const IDENTITY: Identity = Identity {
    app_id: "dev.marcosfarias.UsbguardGui.Headless",
    binary: "usbguard-gui-headless",
    dir_name: "usbguard-gui-headless",
};

/// The frontend's directories (config, state, data) in a temporary directory of the test's own,
/// removed at the end.
struct Home(PathBuf);

impl Home {
    fn new() -> Self {
        let home =
            std::env::temp_dir().join(format!("usbguard-gui-headless-{}", std::process::id()));
        std::fs::create_dir_all(&home).unwrap();
        Self(home)
    }

    fn dirs(&self) -> Dirs {
        let xdg = ["config", "state", "data"].map(|dir| Some(self.0.join(dir).into_os_string()));
        Dirs::under(xdg, None, IDENTITY.dir_name)
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The first event since the last mark that `wanted` takes; fails the test after `WAIT`.
fn until<T>(ui: &mut Headless, what: &str, wanted: impl Fn(&Event) -> Option<T>) -> T {
    ui.until(WAIT, wanted)
        .unwrap_or_else(|| panic!("no {what} within {WAIT:?}; seen: {:#?}", ui.seen()))
}

/// Runs the UI thread until the fake desktop shows what `wanted` takes.
fn shown(ui: &mut Headless, desktop: &FakeDesktop, from: usize, wanted: impl Fn(&Shown) -> bool) {
    for _ in 0..100 {
        if desktop.shown()[from..].iter().any(&wanted) {
            return;
        }
        ui.run_for(Duration::from_millis(50));
    }
    panic!("not shown; shown: {:#?}", desktop.shown());
}

/// A daemon with a keyboard and a mouse beside it, a Helper, and the Helper's clock at `START`.
fn bus() -> FakeBus {
    let bus = FakeBus::new(true, true);
    bus.bus().helper = Some(true);
    bus.bus().other_inputs = 1;
    bus.held.lock().unwrap().now = START;
    let _keyboard = bus
        .fake
        .plug(PluggedDevice::new(0x046d, 0xc31c, "Keyboard"));
    bus
}

#[test]
fn a_headless_frontend_runs_the_session_from_start_to_quit() {
    let bus = bus();
    let desktop = FakeDesktop::default();
    let store = Arc::new(FakeStore::with(&[(
        "saved-desk",
        "Desk",
        "allow id 046d:c31c\nallow id 0781:5567\n",
    )]));

    // start-up, as a frontend's main does it, then the session on what start-up found
    let StartUp::Run(started) = start_up(&IDENTITY, desktop.desktop(true), false) else {
        panic!("start-up did not run");
    };
    let home = Home::new();
    let (parts, _state_changed) = parts(&bus, started.desktop, started.launch, store, &home.dirs());
    let mut ui = Headless::start(parts);
    until(&mut ui, "the window to show", |event| {
        matches!(event, Event::Window(_)).then_some(())
    });
    assert!(ui.window().shown);

    let stick = connects_and_allows(&mut ui, &bus, &desktop);
    applies_a_preset(&mut ui, stick);
    pauses(&mut ui);
    closes_and_quits(&mut ui, &desktop);
}

/// Connects, sees a device plugged in and blocked (with a notification), and allows it.
fn connects_and_allows(ui: &mut Headless, bus: &FakeBus, desktop: &FakeDesktop) -> DeviceHandle {
    until(ui, "the connected state", |event| {
        matches!(event, Event::Connection(State::Connected { .. })).then_some(())
    });
    until(ui, "Protected", |event| match event {
        Event::Protection(view) if view.shown == Some(Protection::Protected) => Some(()),
        _ => None,
    });

    ui.mark();
    let from = desktop.shown().len();
    let stick = bus.fake.plug(PluggedDevice::new(0x0781, 0x5567, "Cruzer"));
    until(ui, "the device blocked", |event| match event {
        Event::DeviceBlocked { handle, .. } if *handle == stick => Some(()),
        _ => None,
    });
    shown(ui, desktop, from, |shown| {
        matches!(shown, Shown::Notification(..))
    });

    ui.mark();
    ui.session().act(stick, Action::Allow, false);
    let outcome = until(ui, "Allow to end", |event| match event {
        Event::DeviceFinished {
            handle, outcome, ..
        } if *handle == stick => Some(outcome.clone()),
        _ => None,
    });
    assert_eq!(outcome, Outcome::Done);
    until(ui, "the device allowed", |event| match event {
        Event::Devices { rows, .. } => rows
            .iter()
            .any(|row| row.handle == stick && row.state == DeviceTarget::Allow)
            .then_some(()),
        _ => None,
    });
    stick
}

/// Applies a saved preset, which becomes the active one.
fn applies_a_preset(ui: &mut Headless, stick: DeviceHandle) {
    let saved = |event: &Event| match event {
        Event::Presets(PresetsEvent::Library(view)) if view.presets.is_saved("saved-desk") => {
            Some(())
        }
        _ => None,
    };
    // the store may have been read before the last mark
    if !ui.seen().iter().any(|event| saved(event).is_some()) {
        until(ui, "the saved preset", saved);
    }
    ui.mark();
    ui.session().apply_preset("saved-desk".to_owned(), false);
    let key = until(ui, "the apply to end", |event| match event {
        Event::Presets(PresetsEvent::Applied { answer, .. }) => Some(answer.key),
        _ => None,
    });
    assert_eq!(key, "done");
    until(ui, "the preset active", |event| match event {
        Event::Presets(PresetsEvent::Active(view))
            if view.id.as_deref() == Some("saved-desk") && view.status == Status::Active =>
        {
            Some(())
        }
        _ => None,
    });
    // the stick is still allowed, now by the preset's rule
    until(ui, "the stick in the rows", |event| match event {
        Event::Devices { rows, .. } => rows
            .iter()
            .any(|row| row.handle == stick && row.state == DeviceTarget::Allow)
            .then_some(()),
        _ => None,
    });
}

/// Pauses protection for 15 minutes; the session shows the time left.
fn pauses(ui: &mut Headless) {
    ui.mark();
    ui.session().pause(15);
    let done = until(ui, "Paused to be done", |event| match event {
        Event::Protected { wanted, outcome } => Some((*wanted, outcome.clone())),
        _ => None,
    });
    assert_eq!(done, (Wanted::Paused, protection::Outcome::Done));
    until(ui, "Paused with its time left", |event| match event {
        Event::Protection(view)
            if view.shown == Some(Protection::Paused) && view.paused_left == Some(15 * 60) =>
        {
            Some(())
        }
        _ => None,
    });
}

/// With a status icon shown, closing the window hides it and the app keeps running; Quit asks
/// first, saying Paused goes on, and then quits with code 0.
fn closes_and_quits(ui: &mut Headless, desktop: &FakeDesktop) {
    ui.mark();
    desktop.hear(Heard::StatusIconShown(true));
    until(ui, "the status icon shown", |event| {
        (*event == Event::StatusIcon(true)).then_some(())
    });
    ui.close_window();
    until(ui, "the window to hide", |event| match event {
        Event::Window(order) => Some(order.clone()),
        _ => None,
    });
    assert!(!ui.window().shown);
    assert_eq!(ui.window().exit, None, "the app keeps running");

    ui.mark();
    ui.session().quit();
    until(ui, "the Quit question", |event| {
        matches!(event, Event::Window(_)).then_some(())
    });
    assert!(ui.window().shown, "the question shows the window");
    assert_eq!(
        ui.window().asks_quit,
        Some(QuitReason {
            paused_minutes: Some(15),
            background: true,
        })
    );
    ui.mark();
    ui.confirm_quit();
    until(ui, "the order to quit", |event| {
        matches!(event, Event::Window(_)).then_some(())
    });
    assert_eq!(ui.window().exit, Some(0));
}
