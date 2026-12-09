//! The session with no toolkit, against the fake daemon and a fake Helper (ADR 0024, ADR 0025):
//! what a frontend sees from connecting to a daemon restart. The UI thread is this test's thread,
//! which runs the closures the session hands it; the Helper's clock is the session's.

mod action;
mod desktop;
mod outside;
mod questions;
mod raw_log;
mod window;

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use crate::desktop::Desktop;
use crate::fake::{FakeClock, FakeLink};
use crate::{Event, Job, Launch, Parts, ProtectionView, Rules, RulesOffer, Session};
use futures_channel::mpsc::UnboundedSender;
use usbguard_gui_core::connection::State;
use usbguard_gui_core::connection::fake::FakeBus;
use usbguard_gui_core::daemon::{
    Daemon, DeviceHandle, DeviceTarget, Parameter, ParameterName, PluggedDevice,
};
use usbguard_gui_core::devices::{Action, Outcome, UsbIds};
use usbguard_gui_core::keeper::LetIn;
use usbguard_gui_core::protection::{self, Protection, Wanted};

const START: u64 = 1_800_000_000;
/// How long a test waits for what it awaits: only a guard against a hang, never the rule under
/// test, so it is far longer than a loaded machine needs.
const WAIT: Duration = Duration::from_secs(60);
/// The wait for a status icon in the tests: far longer than any test runs, so it ends only in a
/// test that asks for a short one ([`Frontend::launch_waiting`]).
const ICON_WAIT: Duration = Duration::from_mins(1);

/// A frontend with no toolkit: it runs what the session hands its UI thread and keeps the events.
struct Frontend {
    bus: FakeBus,
    session: Session,
    jobs: Receiver<Job>,
    events: Receiver<Event>,
    /// Sends the Helper's `StateChanged`.
    state_changed: UnboundedSender<()>,
    /// Every event so far, in order.
    seen: Vec<Event>,
    /// Where [`Self::until`] starts looking in `seen`.
    since: usize,
}

impl Frontend {
    fn start(bus: &FakeBus) -> Self {
        Self::start_with(bus, Desktop::default(), None)
    }

    /// A session with the desktop's parts `desktop` and its settings in `settings_file`.
    fn start_with(bus: &FakeBus, desktop: Desktop, settings_file: Option<PathBuf>) -> Self {
        Self::launch(bus, desktop, settings_file, Launch::default())
    }

    /// [`Self::start_with`], started as `launch` says.
    fn launch(
        bus: &FakeBus,
        desktop: Desktop,
        settings_file: Option<PathBuf>,
        launch: Launch,
    ) -> Self {
        Self::launch_waiting(bus, desktop, settings_file, launch, ICON_WAIT)
    }

    /// [`Self::launch`] with the wait of an action of the desktop file set to `action_wait`.
    fn launch_acting(
        bus: &FakeBus,
        desktop: Desktop,
        launch: Launch,
        action_wait: Duration,
    ) -> Self {
        Self::launch_timed(bus, desktop, None, launch, ICON_WAIT, action_wait)
    }

    /// [`Self::launch`] with the wait for a status icon set to `icon_wait`.
    fn launch_waiting(
        bus: &FakeBus,
        desktop: Desktop,
        settings_file: Option<PathBuf>,
        launch: Launch,
        icon_wait: Duration,
    ) -> Self {
        let action_wait = crate::ACTION_WAIT;
        Self::launch_timed(bus, desktop, settings_file, launch, icon_wait, action_wait)
    }

    /// [`Self::launch`] with both waits set.
    fn launch_timed(
        bus: &FakeBus,
        desktop: Desktop,
        settings_file: Option<PathBuf>,
        launch: Launch,
        icon_wait: Duration,
        action_wait: Duration,
    ) -> Self {
        let (helper, state_changed) = FakeLink::new(bus);
        let (jobs_in, jobs) = channel::<Job>();
        let (events_in, events) = channel();
        let parts = Parts {
            connector: bus.clone(),
            helper,
            clock: Box::new(FakeClock(bus.clone())),
            usb_ids: UsbIds::default,
            sys: "/nonexistent".into(),
            ports_file: None,
            activity_file: None,
            settings_file,
            desktop,
            launch,
            icon_wait,
            action_wait,
            tick: Duration::from_millis(10),
            listing_every: Duration::from_secs(3600),
            services: crate::fake::without_files(bus),
        };
        let session = Session::start(
            parts,
            move |job| jobs_in.send(job).unwrap(),
            move |event| events_in.send(event).unwrap(),
        );
        Self {
            bus: bus.clone(),
            session,
            jobs,
            events,
            state_changed,
            seen: Vec::new(),
            since: 0,
        }
    }

    /// From now on, [`Self::until`] looks only at the events that come after this.
    fn mark(&mut self) {
        self.since = self.seen.len();
    }

    /// The first event since the last [`Self::mark`] that `wanted` takes, running the UI thread
    /// until one arrives; returns what it took.
    fn until<T>(&mut self, what: &str, wanted: impl Fn(&Event) -> Option<T>) -> T {
        if let Some(found) = self.seen[self.since..].iter().find_map(&wanted) {
            return found;
        }
        let end = Instant::now() + WAIT;
        loop {
            let left = end.saturating_duration_since(Instant::now());
            let Ok(job) = self.jobs.recv_timeout(left) else {
                panic!("no {what} within {WAIT:?}; seen: {:#?}", self.seen);
            };
            job();
            while let Ok(event) = self.events.try_recv() {
                let found = wanted(&event);
                self.seen.push(event);
                if let Some(found) = found {
                    return found;
                }
            }
        }
    }

    /// Runs the UI thread until `done` holds, for what the session does without telling the
    /// frontend; it fails only at the hang guard.
    fn settle(&mut self, what: &str, mut done: impl FnMut() -> bool) {
        let end = Instant::now() + WAIT;
        while !done() {
            assert!(
                Instant::now() < end,
                "{what} did not happen within {WAIT:?}"
            );
            self.run_for(Duration::from_millis(10));
        }
    }

    /// Runs the UI thread for `time`, and returns the events it got.
    fn run_for(&mut self, time: Duration) -> Vec<Event> {
        let end = Instant::now() + time;
        let mut got = Vec::new();
        while let Ok(job) = self
            .jobs
            .recv_timeout(end.saturating_duration_since(Instant::now()))
        {
            job();
            while let Ok(event) = self.events.try_recv() {
                got.push(event.clone());
                self.seen.push(event);
            }
        }
        got
    }

    fn protection(
        &mut self,
        what: &str,
        wanted: impl Fn(&ProtectionView) -> bool,
    ) -> ProtectionView {
        self.until(what, |event| match event {
            Event::Protection(view) if wanted(view) => Some(view.clone()),
            _ => None,
        })
    }

    /// Waits for the connected state, and for the Helper's state when the bus has a Helper: it
    /// comes on a thread of its own, and a request to the Helper before it has would find none.
    fn connected(&mut self) -> usize {
        let devices = self.until("the connected state", |event| match event {
            Event::Connection(State::Connected { devices }) => Some(devices.len()),
            _ => None,
        });
        if self.bus.bus().helper == Some(true) {
            let since = std::mem::take(&mut self.since);
            self.until("the Helper's state", |event| {
                matches!(event, Event::Helper(Some(_))).then_some(())
            });
            self.since = since;
        }
        devices
    }

    fn set_now(&self, now: u64) {
        self.bus.held.lock().unwrap().now = now;
    }

    fn implicit(&self) -> DeviceTarget {
        let value = futures_executor::block_on(
            self.bus
                .fake
                .get_parameter(ParameterName::ImplicitPolicyTarget),
        );
        match value {
            Ok(Parameter::ImplicitPolicyTarget(target)) => target,
            other => panic!("not ImplicitPolicyTarget: {other:?}"),
        }
    }
}

impl Drop for Frontend {
    fn drop(&mut self) {
        self.session.stop();
    }
}

fn bus_with_helper() -> FakeBus {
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
fn a_frontend_sees_a_device_blocked_allowed_paused_and_the_daemon_restart() {
    let bus = bus_with_helper();
    let mut ui = Frontend::start(&bus);
    let stick = blocked_then_allowed(&mut ui, &bus);
    paused_ends_by_the_helper_alone(&mut ui, &bus);
    the_daemon_restarts(&mut ui, &bus, stick);
}

/// Connects, sees a device plugged in and blocked, and allows it.
fn blocked_then_allowed(ui: &mut Frontend, bus: &FakeBus) -> DeviceHandle {
    assert_eq!(ui.connected(), 1);
    ui.protection("Protected", |view| {
        view.shown == Some(Protection::Protected) && view.can_pause
    });

    // a device is plugged in and blocked, and shows in the rows and the activity
    ui.mark();
    let stick = bus.fake.plug(PluggedDevice::new(0x0781, 0x5567, "Cruzer"));
    ui.until("the device blocked", |event| match event {
        Event::DeviceBlocked { handle, .. } if *handle == stick => Some(()),
        _ => None,
    });
    let rows = ui.until("the rows with the device", |event| match event {
        Event::Devices { rows, .. } if rows.iter().any(|row| row.handle == stick) => {
            Some(rows.clone())
        }
        _ => None,
    });
    assert!(
        rows.iter()
            .any(|row| row.handle == stick && row.state == DeviceTarget::Block)
    );

    // Allow
    ui.mark();
    ui.session.act(stick, Action::Allow);
    ui.until("busy", |event| (*event == Event::Busy(true)).then_some(()));
    // one prompt at a time: no rule is deleted while the device request waits, and the Rules page says nothing waits
    ui.until("Delete to be off", |event| {
        (*event == Event::RulesBusy(RulesOffer::of(false, true))).then_some(())
    });
    let outcome = ui.until("Allow to end", |event| match event {
        Event::DeviceFinished {
            handle, outcome, ..
        } if *handle == stick => Some(outcome.clone()),
        _ => None,
    });
    assert_eq!(outcome, Outcome::Done);
    ui.until("the device allowed", |event| match event {
        Event::Devices { rows, .. } => rows
            .iter()
            .any(|row| row.handle == stick && row.state == DeviceTarget::Allow)
            .then_some(()),
        _ => None,
    });
    let entries = ui.until("the activity with Allow", |event| match event {
        Event::Activity(view) if view.entries.len() >= 2 => Some(view.entries.clone()),
        _ => None,
    });
    assert_eq!(
        entries.last().map(|entry| entry.event),
        Some(usbguard_gui_core::activity::Event::Allow)
    );

    stick
}

/// Paused shows its time left, is not ended by the session past its deadline, ends when the Helper
/// ends it, and what it let in is blocked after the grace period.
fn paused_ends_by_the_helper_alone(ui: &mut Frontend, bus: &FakeBus) {
    // Paused, with its time left as the Helper's clock moves
    ui.mark();
    ui.session.pause(15);
    let wanted = ui.until("Paused to be done", |event| match event {
        Event::Protected { wanted, outcome } => Some((*wanted, outcome.clone())),
        _ => None,
    });
    assert_eq!(wanted, (Wanted::Paused, protection::Outcome::Done));
    let view = ui.protection("Paused with its deadline", |view| {
        view.shown == Some(Protection::Paused) && view.paused_until.is_some()
    });
    assert_eq!(view.paused_until, Some(START + 15 * 60));
    assert_eq!(view.paused_left, Some(15 * 60));
    ui.mark();
    ui.set_now(START + 60);
    ui.protection("the time left to move", |view| {
        view.paused_left == Some(14 * 60)
    });

    // a device plugged in while Paused is let in
    ui.mark();
    let mouse = bus.fake.plug(PluggedDevice::new(0x046d, 0xc077, "Mouse"));
    ui.until("the device let in", |event| {
        (*event == Event::DeviceLetIn(mouse)).then_some(())
    });

    // past the deadline, nothing in the session ends Paused
    ui.mark();
    ui.set_now(START + 20 * 60);
    ui.protection("no time left", |view| view.paused_left == Some(0));
    let later = ui.run_for(Duration::from_millis(200));
    assert!(
        !later
            .iter()
            .any(|event| matches!(event, Event::PausedEnded { .. })),
        "the session ended Paused: {later:?}"
    );
    assert_eq!(ui.implicit(), DeviceTarget::Allow);
    assert!(
        bus.held
            .lock()
            .unwrap()
            .state
            .hold
            .as_ref()
            .is_some_and(usbguard_gui_core::protection::Hold::paused)
    );

    // the Helper ends it, and says so
    ui.mark();
    futures_executor::block_on(bus.root_helper().end()).unwrap();
    ui.state_changed.unbounded_send(()).unwrap();
    let (late, let_in, block_at) = ui.until("Paused to end", |event| match event {
        Event::PausedEnded {
            late,
            let_in,
            block_at,
        } => Some((*late, let_in.clone(), *block_at)),
        _ => None,
    });
    assert!(!late);
    assert_eq!(let_in, [mouse]);
    assert_eq!(block_at, Some(START + 20 * 60 + 60));
    ui.protection("Protected again", |view| {
        view.shown == Some(Protection::Protected) && view.paused_until.is_none()
    });

    // after the grace period, what Paused let in is blocked and the hold settled
    ui.mark();
    ui.set_now(START + 22 * 60);
    let blocked = ui.until("the let-in devices blocked", |event| match event {
        Event::LetInBlocked(results) => Some(results.clone()),
        _ => None,
    });
    assert_eq!(blocked, [(mouse, LetIn::Blocked)]);
    ui.settle("the hold settled", || {
        bus.held.lock().unwrap().state.hold.is_none()
    });
}

/// The daemon stops and starts again: not running, then connected again with new handles.
fn the_daemon_restarts(ui: &mut Frontend, bus: &FakeBus, stick: DeviceHandle) {
    // the daemon restarts (ADR 0017): not running, then connected again with new handles
    ui.mark();
    bus.stop();
    ui.until("not running", |event| {
        (*event == Event::Connection(State::NotRunning)).then_some(())
    });
    ui.until("the rules cleared", |event| {
        (*event == Event::Rules(Rules::Cleared)).then_some(())
    });
    ui.protection("no state while not connected", |view| view.shown.is_none());
    ui.mark();
    bus.start();
    assert_eq!(ui.connected(), 3);
    let rows = ui.until("the rows again", |event| match event {
        Event::Devices { rows, .. } if !rows.is_empty() => Some(rows.clone()),
        _ => None,
    });
    assert!(
        rows.iter().all(|row| row.handle != stick),
        "the old handles are gone"
    );
    ui.protection("Protected after the restart", |view| {
        view.shown == Some(Protection::Protected)
    });
}

#[test]
fn a_daemon_that_restarts_behind_its_bridge_is_found_again_at_the_next_listing() {
    let bus = bus_with_helper();
    let mut ui = Frontend::start(&bus);
    ui.connected();
    bus.bus().sleep_parks = true;
    let slept = bus.bus().slept.len();
    ui.mark();
    bus.fake.set_bridge_connected(false);
    // the window gains focus: the listing finds the daemon gone
    ui.session.window_active(true);
    ui.until("not running", |event| {
        (*event == Event::Connection(State::NotRunning)).then_some(())
    });
    // the loop, on its own thread, asks again by itself and waits between two goes: a wake before it waits
    // would wake nobody
    ui.settle("the loop's wait for the bridge", || {
        bus.bus().slept.len() > slept
    });
    // it is back, on its configuration and with new handles, and the loop finds it by itself
    ui.mark();
    bus.fake.restart_behind_bridge();
    bus.fake.set_bridge_connected(true);
    bus.wake();
    ui.connected();
}

#[test]
fn without_the_helper_paused_is_not_offered() {
    let bus = FakeBus::new(true, true);
    let mut ui = Frontend::start(&bus);
    ui.connected();
    let view = ui.protection("Protected", |view| {
        view.shown == Some(Protection::Protected)
    });
    assert!(!view.can_pause);
    ui.until("no helper state", |event| {
        (*event == Event::Helper(None)).then_some(())
    });
    ui.session.pause(15);
    let outcome = ui.until("Paused refused", |event| match event {
        Event::Protected {
            wanted: Wanted::Paused,
            outcome,
        } => Some(outcome.clone()),
        _ => None,
    });
    assert_eq!(outcome, protection::Outcome::NoHelper);
}

#[test]
fn a_second_device_request_while_one_waits_is_busy() {
    let bus = bus_with_helper();
    let stick = bus.fake.plug(PluggedDevice::new(0x0781, 0x5567, "Cruzer"));
    let mut ui = Frontend::start(&bus);
    ui.connected();
    bus.fake
        .hold_next(usbguard_gui_core::daemon::Call::ApplyDevicePolicy);
    ui.session.act(stick, Action::Allow);
    ui.until("busy", |event| (*event == Event::Busy(true)).then_some(()));
    ui.session.act(stick, Action::Block);
    let outcome = ui.until("the second to be refused", |event| match event {
        Event::DeviceFinished {
            action: Action::Block,
            outcome,
            ..
        } => Some(outcome.clone()),
        _ => None,
    });
    assert_eq!(outcome, Outcome::Busy);
    // the call may not have reached the daemon yet: let it go until it has
    while !ui.seen.iter().any(|event| {
        matches!(
            event,
            Event::DeviceFinished {
                action: Action::Allow,
                ..
            }
        )
    }) {
        bus.fake.release();
        ui.run_for(Duration::from_millis(20));
    }
    let outcome = ui.until("the first to end", |event| match event {
        Event::DeviceFinished {
            action: Action::Allow,
            outcome,
            ..
        } => Some(outcome.clone()),
        _ => None,
    });
    assert_eq!(outcome, Outcome::Done);
    ui.until("not busy", |event| {
        (*event == Event::Busy(false)).then_some(())
    });
}

#[test]
fn the_rules_are_listed_on_focus_and_a_removal_is_answered() {
    let bus = bus_with_helper();
    let stick = bus.fake.plug(PluggedDevice::new(0x0781, 0x5567, "Cruzer"));
    let mut ui = Frontend::start(&bus);
    ui.connected();
    ui.session
        .act(stick, Action::AllowAlways { only_port: false });
    ui.until("Allow always started", |event| {
        (*event == Event::AllowAlwaysStarted).then_some(())
    });
    ui.until("Allow always ended", |event| {
        (*event == Event::AllowAlwaysEnded { changed: true }).then_some(())
    });
    let (id, listed_label) = ui.until("the rule listed", |event| match event {
        Event::Rules(Rules::Listed { rows, .. }) => {
            rows.first().map(|row| (row.id, row.label().to_owned()))
        }
        _ => None,
    });
    ui.mark();
    ui.session.remove_rule(id);
    ui.until("the removal busy", |event| {
        (*event == Event::RulesBusy(RulesOffer::of(true, false))).then_some(())
    });
    let (key, label) = ui.until("the removal to end", |event| match event {
        Event::RuleRemoved { outcome, label, .. } => Some((outcome.key(), label.clone())),
        _ => None,
    });
    assert_eq!(key, "done");
    // the sentence names the rule as it was listed, though it is gone by now
    assert_eq!(label, listed_label);
    ui.until("the empty listing", |event| match event {
        Event::Rules(Rules::Listed { rows, .. }) if rows.is_empty() => Some(()),
        _ => None,
    });
    ui.mark();
    ui.session.window_active(true);
    ui.until("a listing on focus", |event| {
        matches!(event, Event::Rules(Rules::Listed { .. })).then_some(())
    });
}

#[test]
fn a_port_correction_is_kept_and_the_ports_are_read_again() {
    let bus = bus_with_helper();
    let mut ui = Frontend::start(&bus);
    ui.connected();
    ui.mark();
    ui.session.correct_ports(crate::PortCorrection::AddLayout {
        name: "Desk".to_owned(),
        copy: false,
    });
    let names = ui.until("the new layout", |event| match event {
        Event::Ports(view) if !view.layouts.layouts.is_empty() => {
            Some(view.layouts.names().map(str::to_owned).collect::<Vec<_>>())
        }
        _ => None,
    });
    assert_eq!(names, ["Desk"]);
}

#[test]
fn the_activity_can_be_cleared() {
    let bus = bus_with_helper();
    let mut ui = Frontend::start(&bus);
    ui.connected();
    ui.mark();
    let _stick = bus.fake.plug(PluggedDevice::new(0x0781, 0x5567, "Cruzer"));
    ui.until("an entry", |event| match event {
        Event::Activity(view) if !view.entries.is_empty() => Some(()),
        _ => None,
    });
    ui.mark();
    ui.session.clear_activity();
    ui.until("no entries", |event| match event {
        Event::Activity(view) if view.entries.is_empty() => Some(()),
        _ => None,
    });
}

/// The layout dialog's answer: a blank name does nothing, a rename needs a layout to rename.
#[test]
fn the_layout_dialog_makes_a_correction_from_its_form() {
    use crate::{LayoutForm, PortCorrection};
    assert_eq!(
        PortCorrection::from_layout_form(LayoutForm::New, "  Dock "),
        Some(PortCorrection::AddLayout {
            name: "Dock".to_owned(),
            copy: false
        })
    );
    assert_eq!(
        PortCorrection::from_layout_form(LayoutForm::Duplicate, "Dock"),
        Some(PortCorrection::AddLayout {
            name: "Dock".to_owned(),
            copy: true
        })
    );
    assert_eq!(
        PortCorrection::from_layout_form(LayoutForm::Rename(2), "Desk"),
        Some(PortCorrection::RenameLayout {
            index: 2,
            name: "Desk".to_owned()
        })
    );
    assert_eq!(
        PortCorrection::from_layout_form(LayoutForm::New, "   "),
        None
    );
    assert_eq!(
        PortCorrection::from_layout_form(LayoutForm::Rename(0), ""),
        None
    );
    // what the dialog's Save follows as the name is typed
    assert!(PortCorrection::layout_name_usable(" Dock "));
    assert!(!PortCorrection::layout_name_usable(""));
    assert!(!PortCorrection::layout_name_usable("  \t"));
}

/// The layout dialog core offers has the form the session's correction is made from.
#[test]
fn a_layout_dialog_of_core_has_its_form() {
    use crate::LayoutForm;
    use usbguard_gui_core::ports::Layouts;
    use usbguard_gui_core::ports::dialog::{LayoutAsk, LayoutDialog};
    let mut layouts = Layouts::default();
    layouts.add("Dock", false);
    let form = |ask| LayoutDialog::of(ask, &layouts).and_then(|dialog| LayoutForm::of(&dialog));
    assert_eq!(form(LayoutAsk::New), Some(LayoutForm::New));
    assert_eq!(form(LayoutAsk::Duplicate), Some(LayoutForm::Duplicate));
    let active = layouts.active_index().expect("a layout");
    assert_eq!(form(LayoutAsk::Rename), Some(LayoutForm::Rename(active)));
}

/// Delete on the Rules page takes a click only while no prompt is waited for, whoever asked for it.
#[test]
fn delete_is_off_while_a_rule_or_a_device_waits_for_its_prompt() {
    let idle = RulesOffer::default();
    assert!(idle.delete && !idle.waiting);
    let removing = RulesOffer::of(true, false);
    assert!(!removing.delete && removing.waiting);
    let device = RulesOffer::of(false, true);
    assert!(!device.delete);
    assert!(!device.waiting, "the page's own banner is for a delete");
    assert!(!RulesOffer::of(true, true).delete);
}
