//! The system's own text of a failure reaches the log once, where the failure arises, and not in the words the user
//! reads (ADR 0026): the catalog builds those, and logs nothing.

use std::sync::{Mutex, Once};

use super::{Frontend, bus_with_helper};
use crate::{Event, Rules};
use usbguard_gui_core::connection::State;
use usbguard_gui_core::daemon::{Call, Failure, PluggedDevice};
use usbguard_gui_core::devices::{Action, Outcome};
use usbguard_gui_core::text::Message;

static LINES: Mutex<Vec<String>> = Mutex::new(Vec::new());

struct Capture;

impl log::Log for Capture {
    fn enabled(&self, _: &log::Metadata) -> bool {
        true
    }

    fn log(&self, record: &log::Record) {
        LINES.lock().unwrap().push(record.args().to_string());
    }

    fn flush(&self) {}
}

/// Installs the capturing logger (once for the test binary: no other test installs one).
pub(super) fn capture() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        log::set_logger(&Capture).expect("no other logger");
        log::set_max_level(log::LevelFilter::Info);
    });
}

/// How many lines so far hold every one of `parts`.
pub(super) fn count(parts: &[&str]) -> usize {
    LINES
        .lock()
        .unwrap()
        .iter()
        .filter(|line| parts.iter().all(|part| line.contains(part)))
        .count()
}

#[test]
fn a_failed_device_action_logs_its_raw_text_once() {
    capture();
    let bus = bus_with_helper();
    let stick = bus.fake.plug(PluggedDevice::new(0x0781, 0x5567, "Cruzer"));
    let mut ui = Frontend::start(&bus);
    ui.connected();
    bus.fake.fail_next(Call::ApplyDevicePolicy, Failure::Fails);
    ui.mark();
    ui.session.act(stick, Action::Allow, false);
    let outcome = ui.until("Allow to end", |event| match event {
        Event::DeviceFinished { outcome, .. } => Some(outcome.clone()),
        _ => None,
    });
    assert!(matches!(outcome, Outcome::Failed { .. }), "{outcome:?}");
    assert_eq!(count(&["device action", "failed: the call failed"]), 1);
    // the words the user reads hold none of it
    let said = Message::device_outcome("Cruzer", &outcome).expect("a message");
    assert!(
        !usbguard_gui_core::text::show(&said)
            .text
            .contains("the call failed"),
        "{said:?}"
    );
}

#[test]
fn a_failed_removal_logs_its_raw_text_once() {
    capture();
    let bus = bus_with_helper();
    let stick = bus.fake.plug(PluggedDevice::new(0x0781, 0x5567, "Cruzer"));
    let mut ui = Frontend::start(&bus);
    ui.connected();
    ui.session
        .act(stick, Action::AllowAlways { only_port: false }, false);
    ui.until("Allow always ended", |event| {
        (*event == Event::AllowAlwaysEnded { changed: true }).then_some(())
    });
    let id = ui.until("the rule listed", |event| match event {
        Event::Rules(Rules::Listed { rows, .. }) => rows.first().map(|row| row.id),
        _ => None,
    });
    bus.fake.fail_next(Call::RemoveRule, Failure::Fails);
    ui.mark();
    ui.session.remove_rule(id, false);
    let outcome = ui.until("the removal to end", |event| match event {
        Event::RuleRemoved { outcome, .. } => Some(outcome.clone()),
        _ => None,
    });
    assert_eq!(outcome.key(), "error");
    assert_eq!(count(&["rule removal failed: the call failed"]), 1);
}

#[test]
fn an_incompatible_service_logs_what_it_lacks_once() {
    capture();
    let bus = bus_with_helper();
    bus.bus().incompatible = Some("raw-lacks-a-method".to_owned());
    let mut ui = Frontend::start(&bus);
    let state = ui.until("the incompatible state", |event| match event {
        Event::Connection(state @ State::Incompatible(_)) => Some(state.clone()),
        _ => None,
    });
    assert_eq!(state.detail(), "");
    assert_eq!(count(&["incompatible: raw-lacks-a-method"]), 1);
}
