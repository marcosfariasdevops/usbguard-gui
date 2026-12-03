//! The session against a fake desktop: what it shows through each part of the seam (ADR 0024),
//! the settings it keeps, and the screen lock it hands the keeper.

use std::fs;
use std::path::PathBuf;

use usbguard_gui_core::desktop::{Look, MenuItem, Note};
use usbguard_gui_core::protection::Protection;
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

/// Runs the UI thread until the fake desktop shows what `wanted` takes.
fn shown(ui: &mut Frontend, desktop: &FakeDesktop, wanted: impl Fn(&[Shown]) -> bool) {
    for _ in 0..500 {
        if wanted(&desktop.shown()) {
            return;
        }
        ui.run_for(std::time::Duration::from_millis(10));
    }
    panic!("not shown; the desktop has {:#?}", desktop.shown());
}

#[test]
fn the_status_icon_and_notifications_go_through_the_seam() {
    let bus = bus_with_helper();
    let desktop = FakeDesktop::default();
    let mut ui = Frontend::start_with(&bus, desktop.desktop(true), None);
    ui.connected();
    let look = Look {
        icon: "security-high".to_owned(),
        title: "USBGuard".to_owned(),
        tooltip: "Protected".to_owned(),
        attention: false,
    };
    let menu = vec![MenuItem {
        key: "open".to_owned(),
        label: "Open".to_owned(),
        ..MenuItem::default()
    }];
    let note = Note {
        title: "Blocked".to_owned(),
        ..Note::default()
    };
    ui.session.show_status_icon(look.clone(), menu.clone());
    ui.session.notify("device-7", note.clone());
    ui.session.withdraw("device-7");
    shown(&mut ui, &desktop, |shown| {
        shown.ends_with(&[
            Shown::StatusIcon(look.clone(), menu.clone()),
            Shown::Notification("device-7".to_owned(), note.clone()),
            Shown::Withdrawn("device-7".to_owned()),
        ])
    });
}

#[test]
fn what_the_desktop_hears_reaches_the_frontend_with_the_token_as_a_value() {
    let bus = bus_with_helper();
    let desktop = FakeDesktop::default();
    let mut ui = Frontend::start_with(&bus, desktop.desktop(true), None);
    ui.connected();
    ui.mark();
    desktop.hear(Heard::StatusIconShown(true));
    desktop.hear(Heard::StatusIconClicked);
    desktop.hear(Heard::MenuChosen("pause:15".to_owned()));
    desktop.hear(Heard::NotificationAction {
        key: "device-7".to_owned(),
        action: "allow".to_owned(),
    });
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
                Event::StatusIcon(_)
                    | Event::StatusIconClicked
                    | Event::MenuChosen(_)
                    | Event::NotificationAction { .. }
                    | Event::Window(Order::Raise { .. })
            )
        })
        .cloned()
        .collect();
    assert_eq!(
        heard,
        [
            Event::StatusIcon(true),
            Event::StatusIconClicked,
            Event::MenuChosen("pause:15".to_owned()),
            Event::NotificationAction {
                key: "device-7".to_owned(),
                action: "allow".to_owned(),
            },
            Event::Window(Order::Raise {
                token: Some("tok-1".to_owned())
            }),
            Event::Window(Order::Raise { token: None }),
        ]
    );
}

#[test]
fn without_a_status_icon_nothing_is_shown_and_none_is_said_to_be() {
    let bus = bus_with_helper();
    let desktop = FakeDesktop::default();
    let mut ui = Frontend::start_with(&bus, desktop.desktop(false), None);
    ui.connected();
    desktop.hear(Heard::StatusIconShown(true));
    ui.session
        .show_status_icon(Look::default(), vec![MenuItem::default()]);
    ui.session.notify("busy", Note::default());
    shown(&mut ui, &desktop, |shown| {
        shown.contains(&Shown::Notification("busy".to_owned(), Note::default()))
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
    shown(&mut ui, &desktop, |shown| shown == [Shown::Autostart(true)]);
    assert_eq!(ui.session.settings().settings, Settings::default());

    ui.mark();
    ui.session.set(Setting::Autostart, false);
    let (settings, _) = settings_event(&mut ui);
    assert!(!settings.autostart);
    shown(&mut ui, &desktop, |shown| {
        shown == [Shown::Autostart(true), Shown::Autostart(false)]
    });
    ui.mark();
    ui.session.set(Setting::StartMinimized, false);
    let (settings, _) = settings_event(&mut ui);
    assert!(!settings.start_minimized);
    let written = fs::read_to_string(dir.settings()).unwrap();
    assert!(written.contains("autostart = false"), "{written}");
    assert!(written.contains("start-minimized = false"), "{written}");
    // only Autostart reaches the desktop
    assert_eq!(desktop.shown().len(), 2);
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
    assert_eq!(desktop.shown(), []);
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
