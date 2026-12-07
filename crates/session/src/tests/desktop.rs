//! The session against a fake desktop: what it shows through each part of the seam (ADR 0024),
//! the settings it keeps, and the screen lock it hands the keeper.

use std::fs;
use std::path::PathBuf;

use usbguard_gui_core::daemon::{Call, PluggedDevice};
use usbguard_gui_core::devices::Action;
use usbguard_gui_core::protection::{self, Protection, Wanted};
use usbguard_gui_core::store::{Problem, Settings};

use super::{Frontend, bus_with_helper};
use crate::desktop::Heard;
use crate::desktop::fake::{FakeDesktop, Shown};
use crate::settings::Setting;
use crate::{Event, Order};

/// A settings file of its own under the system's temporary directory, removed when dropped.
struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "usbguard-gui-session-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn settings(&self) -> PathBuf {
        self.0.join("settings.toml")
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn settings_event(ui: &mut Frontend) -> (Settings, Option<Problem>) {
    ui.until("the settings", |event| match event {
        Event::Settings(view) => Some((view.settings.clone(), view.problem.clone())),
        _ => None,
    })
}

/// The settings once they are as `wanted` takes them: the session also sends them when what it knows beside the
/// file changes (the Helper found, say), so the next event need not be the answer to a change.
fn settings_once(ui: &mut Frontend, wanted: fn(&Settings) -> bool) -> Settings {
    ui.until("the settings changed", |event| match event {
        Event::Settings(view) if wanted(&view.settings) => Some(view.settings.clone()),
        _ => None,
    })
}

/// What the session set autostart to, in order.
fn autostart(shown: &[Shown]) -> Vec<bool> {
    shown
        .iter()
        .filter_map(|shown| match shown {
            Shown::Autostart(on) => Some(*on),
            _ => None,
        })
        .collect()
}

/// Runs the UI thread until the fake desktop shows what `wanted` takes.
fn shown(ui: &mut Frontend, desktop: &FakeDesktop, wanted: impl Fn(&[Shown]) -> bool) {
    ui.settle("the wanted state shown", || wanted(&desktop.shown()));
}

#[test]
fn what_the_desktop_hears_reaches_the_frontend_with_the_token_as_a_value() {
    let bus = bus_with_helper();
    let desktop = FakeDesktop::default();
    let mut ui = Frontend::start_with(&bus, desktop.desktop(true), None);
    ui.connected();
    ui.mark();
    desktop.hear(Heard::StatusIconShown(true));
    desktop.hear(Heard::Raise(Some("tok-1".to_owned())));
    desktop.hear(Heard::Raise(None));
    ui.until("the second raise", |event| {
        matches!(event, Event::Window(Order::Raise { token: None })).then_some(())
    });
    let heard: Vec<Event> = ui.seen[ui.since..]
        .iter()
        .filter(|event| {
            matches!(
                event,
                Event::StatusIcon(_) | Event::Window(Order::Raise { .. })
            )
        })
        .cloned()
        .collect();
    assert_eq!(
        heard,
        [
            Event::StatusIcon(true),
            Event::Window(Order::Raise {
                token: Some("tok-1".to_owned())
            }),
            Event::Window(Order::Raise { token: None }),
        ]
    );
}

#[test]
fn without_a_status_icon_the_notifications_still_show_and_no_icon_is_said_to_be() {
    let bus = bus_with_helper();
    let desktop = FakeDesktop::default();
    let mut ui = Frontend::start_with(&bus, desktop.desktop(false), None);
    ui.connected();
    desktop.hear(Heard::StatusIconShown(true));
    let stick = bus.fake.plug(usbguard_gui_core::daemon::PluggedDevice::new(
        0x0781, 0x5567, "Cruzer",
    ));
    let key = format!("device-{}", stick.0);
    shown(&mut ui, &desktop, |shown| {
        shown
            .iter()
            .any(|shown| matches!(shown, Shown::Notification(k, _) if *k == key))
    });
    assert!(
        !desktop
            .shown()
            .iter()
            .any(|shown| matches!(shown, Shown::StatusIcon(..)))
    );
    assert!(
        !ui.seen
            .iter()
            .any(|event| matches!(event, Event::StatusIcon(_)))
    );
}

#[test]
fn the_first_run_writes_the_defaults_and_turns_autostart_on() {
    let dir = Dir::new("first-run");
    let bus = bus_with_helper();
    let desktop = FakeDesktop::default();
    let mut ui = Frontend::start_with(&bus, desktop.desktop(true), Some(dir.settings()));
    let (settings, problem) = settings_event(&mut ui);
    assert_eq!(settings, Settings::default());
    assert_eq!(problem, None);
    assert!(dir.settings().exists());
    shown(&mut ui, &desktop, |shown| autostart(shown) == [true]);
    assert_eq!(ui.session.settings().settings, Settings::default());

    ui.mark();
    ui.session.set(Setting::Autostart, false);
    let settings = settings_once(&mut ui, |settings| !settings.autostart);
    assert!(settings.start_minimized);
    shown(&mut ui, &desktop, |shown| autostart(shown) == [true, false]);
    ui.mark();
    ui.session.set(Setting::StartMinimized, false);
    let settings = settings_once(&mut ui, |settings| !settings.start_minimized);
    assert!(!settings.autostart);
    let written = fs::read_to_string(dir.settings()).unwrap();
    assert!(written.contains("autostart = false"), "{written}");
    assert!(written.contains("start-minimized = false"), "{written}");
    // only Autostart reaches the desktop
    assert_eq!(autostart(&desktop.shown()), [true, false]);
}

#[test]
fn a_later_run_reads_the_settings_and_leaves_autostart_alone() {
    let dir = Dir::new("later-run");
    fs::write(
        dir.settings(),
        "version = 1\nautostart = false\nlock-on-screen-lock = true\n",
    )
    .unwrap();
    let bus = bus_with_helper();
    let desktop = FakeDesktop::default();
    let mut ui = Frontend::start_with(&bus, desktop.desktop(true), Some(dir.settings()));
    // known before the first event, for a frontend that builds its window first
    assert!(ui.session.settings().settings.lock_on_screen_lock);
    let (settings, problem) = settings_event(&mut ui);
    assert!(!settings.autostart);
    assert_eq!(problem, None);
    ui.run_for(std::time::Duration::from_millis(100));
    assert_eq!(autostart(&desktop.shown()), Vec::<bool>::new());
}

#[test]
fn the_screen_lock_reaches_the_keeper_when_the_setting_is_on() {
    let dir = Dir::new("screen");
    fs::write(dir.settings(), "version = 1\nlock-on-screen-lock = true\n").unwrap();
    let bus = bus_with_helper();
    let desktop = FakeDesktop::default();
    let mut ui = Frontend::start_with(&bus, desktop.desktop(true), Some(dir.settings()));
    ui.connected();
    ui.protection("Protected", |view| {
        view.shown == Some(Protection::Protected)
    });
    ui.mark();
    desktop.hear(Heard::ScreenLocked(true));
    ui.until("the screen locked", |event| {
        matches!(event, Event::ScreenLocked(true)).then_some(())
    });
    ui.protection("Locked as the screen locked", |view| {
        view.shown == Some(Protection::Locked)
    });
    ui.mark();
    desktop.hear(Heard::ScreenLocked(false));
    ui.until("Locked is over", |event| {
        matches!(event, Event::Unlocked { .. }).then_some(())
    });
    ui.protection("Protected again", |view| {
        view.shown == Some(Protection::Protected)
    });
}

#[test]
fn a_lock_asked_for_while_another_change_runs_is_carried_out_when_that_one_ends() {
    let dir = Dir::new("screen-busy");
    let bus = bus_with_helper();
    let stick = bus.fake.plug(PluggedDevice::new(0x0781, 0x5567, "Cruzer"));
    let desktop = FakeDesktop::default();
    let mut ui = Frontend::start_with(&bus, desktop.desktop(true), Some(dir.settings()));
    ui.connected();
    ui.protection("Protected", |view| {
        view.shown == Some(Protection::Protected)
    });
    desktop.hear(Heard::ScreenLocked(true));
    ui.until("the screen locked", |event| {
        matches!(event, Event::ScreenLocked(true)).then_some(())
    });
    // a device change waits, as for its password
    bus.fake.hold_next(Call::ApplyDevicePolicy);
    ui.session.act(stick, Action::Allow, false);
    ui.until("busy", |event| (*event == Event::Busy(true)).then_some(()));
    ui.mark();
    // the setting turned on with the screen locked asks for Locked at once
    ui.session.set(Setting::LockOnScreenLock, true);
    let outcome = ui.until("the lock's answer", |event| match event {
        Event::Protected {
            wanted: Wanted::Locked,
            outcome,
        } => Some(outcome.clone()),
        _ => None,
    });
    assert_eq!(outcome, protection::Outcome::Busy);
    // the call may not have reached the daemon yet: let it go until it has
    let end = std::time::Instant::now() + super::WAIT;
    while !ui
        .seen
        .iter()
        .any(|event| matches!(event, Event::DeviceFinished { .. }))
    {
        assert!(
            std::time::Instant::now() < end,
            "the device change did not end within {:?}",
            super::WAIT
        );
        bus.fake.release();
        ui.run_for(std::time::Duration::from_millis(20));
    }
    // the tests' clock stands still: the end of the device change is what brings the lock
    ui.protection("Locked once the other change ended", |view| {
        view.shown == Some(Protection::Locked)
    });
}

#[test]
fn the_settings_say_whether_the_desktop_tells_of_the_screen_lock() {
    let bus = bus_with_helper();
    let desktop = FakeDesktop::default();
    let mut ui = Frontend::start_with(&bus, desktop.desktop(true), None);
    // taken as available until the desktop says
    assert!(ui.session.settings().screen_lock_available);
    desktop.hear(Heard::ScreenLockAvailable(false));
    ui.until("the setting unavailable", |event| match event {
        Event::Settings(view) if !view.screen_lock_available => Some(()),
        _ => None,
    });
    assert!(!ui.session.settings().screen_lock_available);
    // a change of a setting keeps what the desktop said
    ui.session.set(Setting::LockOnScreenLock, true);
    ui.until("the change", |event| match event {
        Event::Settings(view) if view.settings.lock_on_screen_lock => {
            assert!(!view.screen_lock_available);
            Some(())
        }
        _ => None,
    });
    desktop.hear(Heard::ScreenLockAvailable(true));
    ui.until("the setting available again", |event| match event {
        Event::Settings(view) if view.screen_lock_available => Some(()),
        _ => None,
    });
}

#[test]
fn a_helper_that_does_not_answer_read_state_is_said_in_the_settings() {
    // no Helper on the bus: nothing answers ReadState, which the screen lock's hold needs
    let bus = super::FakeBus::new(true, true);
    let desktop = FakeDesktop::default();
    let mut ui = Frontend::start_with(&bus, desktop.desktop(true), None);
    ui.until("the Helper not answering", |event| match event {
        Event::Settings(view) if !view.helper_keeps_state => Some(()),
        _ => None,
    });
    assert!(!ui.session.settings().helper_keeps_state);
    // and one that answers is
    let bus = bus_with_helper();
    let mut ui = Frontend::start_with(&bus, desktop.desktop(true), None);
    ui.connected();
    ui.protection("Protected", |view| {
        view.shown == Some(Protection::Protected)
    });
    assert!(ui.session.settings().helper_keeps_state);
}

#[test]
fn without_a_screen_lock_part_the_setting_is_unavailable() {
    let bus = bus_with_helper();
    let desktop = FakeDesktop::default();
    let mut parts = desktop.desktop(true);
    parts.screen_lock = None;
    let mut ui = Frontend::start_with(&bus, parts, None);
    ui.until("the setting unavailable", |event| match event {
        Event::Settings(view) if !view.screen_lock_available => Some(()),
        _ => None,
    });
    assert!(!ui.session.settings().screen_lock_available);
}

#[test]
fn the_screen_lock_leaves_protection_alone_when_the_setting_is_off() {
    let bus = bus_with_helper();
    let desktop = FakeDesktop::default();
    // no file: the defaults, with Locked on screen lock off
    let mut ui = Frontend::start_with(&bus, desktop.desktop(true), None);
    ui.connected();
    ui.protection("Protected", |view| {
        view.shown == Some(Protection::Protected)
    });
    ui.mark();
    desktop.hear(Heard::ScreenLocked(true));
    ui.until("the screen locked", |event| {
        matches!(event, Event::ScreenLocked(true)).then_some(())
    });
    let later = ui.run_for(std::time::Duration::from_millis(200));
    assert!(
        !later.iter().any(|event| matches!(
            event,
            Event::Protection(view) if view.shown == Some(Protection::Locked)
        )),
        "{later:#?}"
    );
}

#[test]
fn a_settings_file_problem_logs_its_text_once() {
    super::raw_log::capture();
    let dir = Dir::new("raw-log");
    fs::write(dir.settings(), "version = 7\n").unwrap();
    let bus = bus_with_helper();
    let desktop = FakeDesktop::default();
    let mut ui = Frontend::start_with(&bus, desktop.desktop(true), Some(dir.settings()));
    let (_, problem) = settings_event(&mut ui);
    assert_eq!(problem, Some(Problem::Newer(7)));
    assert_eq!(super::raw_log::count(&["settings not saved: newer: 7"]), 1);
}
