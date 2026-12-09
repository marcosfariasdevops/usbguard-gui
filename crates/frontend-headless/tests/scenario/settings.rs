//! Settings: each one changed through the session, shown back, kept in the settings file and read
//! again when the app starts again; Autostart goes through the desktop seam.

use std::sync::Arc;

use usbguard_gui_core::connection::State;
use usbguard_gui_core::connection::fake::FakeBus;
use usbguard_gui_session::desktop::Heard;
use usbguard_gui_session::fake::{FakeStore, Shown};
use usbguard_gui_session::{Event, Setting, SettingsView};

use crate::common::{Frontend, Home, bus};

#[test]
fn each_setting_is_saved_and_read_back() {
    let bus = bus(true, &["allow id 046d:c31c"]);
    let home = Home::new();
    let mut app = Frontend::start(&home, &bus, Arc::new(FakeStore::default()));

    // the defaults, as the first Settings event and the session's own copy say
    let first = app.until("the settings", |event| match event {
        Event::Settings(view) => Some(view.clone()),
        _ => None,
    });
    assert!(first.settings.autostart && first.settings.start_minimized);
    assert!(!first.settings.lock_on_screen_lock);
    assert!(
        first.screen_lock_available,
        "taken as available until the desktop says"
    );
    assert!(first.start_minimized_usable() && first.lock_usable());
    assert_eq!(first.problem, None);
    assert!(first.path.is_some(), "the settings are kept in a file");
    // the session's own copy is the latest one: the Helper is known by then
    let offered = app.until("the option offered", settings(|view| view.lock_offered));
    assert_eq!(app.ui.session().settings(), offered);

    for (setting, on) in [
        (Setting::StartMinimized, false),
        (Setting::LockOnScreenLock, true),
        (Setting::Autostart, false),
    ] {
        app.ui.mark();
        app.ui.session().set(setting, on);
        let view = app.until("the setting changed", |event| match event {
            Event::Settings(view) if read(view, setting) == on => Some(view.clone()),
            _ => None,
        });
        assert_eq!(app.ui.session().settings(), view);
    }
    // the desktop says it does not tell of the screen lock: the setting is shown unavailable
    app.desktop.hear(Heard::ScreenLockAvailable(false));
    let view = app.until("the screen lock unavailable", |event| match event {
        Event::Settings(view) if !view.screen_lock_available => Some(view.clone()),
        _ => None,
    });
    assert!(view.settings.lock_on_screen_lock, "the choice is kept");
    // what a page shows of it is the session's: the switch stays usable as the way out, and the note says why
    assert!(view.lock_usable());
    assert_ne!(view.lock_note(), first.lock_note());
    assert!(
        !view.start_minimized_usable(),
        "Autostart is off since the loop above"
    );
    assert_eq!(app.ui.session().settings(), view);
    // turning Autostart off went through the desktop, which is where the session starts it
    app.shown(0, |shown| *shown == Shown::Autostart(false));
    drop(app);

    // the app started again reads what was saved
    let mut app = Frontend::start(&home, &bus, Arc::new(FakeStore::default()));
    let view = app.until("the settings read again", |event| match event {
        Event::Settings(view) => Some(view.clone()),
        _ => None,
    });
    assert!(!view.settings.autostart && !view.settings.start_minimized);
    assert!(view.settings.lock_on_screen_lock);
    assert_eq!(view.problem, None);
}

#[test]
fn the_screen_lock_option_is_offered_with_the_helper_and_warns_of_a_lock_out() {
    // the keyboard on USB is the only one
    let bus = bus(true, &["allow id 046d:c31c"]);
    bus.bus().other_inputs = 0;
    let home = Home::new();
    let mut app = Frontend::start(&home, &bus, Arc::new(FakeStore::default()));
    let view = app.until("the option offered", settings(|view| view.lock_offered));
    assert_eq!(view.lock_out_warning(), None, "the option is off");

    // turned on: the session looks by itself at what Locked would stop, and the view warns
    app.ui.mark();
    app.ui.session().set(Setting::LockOnScreenLock, true);
    let view = app.until(
        "the warning",
        settings(|view| view.lock_out_warning().is_some()),
    );
    assert!(view.settings.lock_on_screen_lock);
    assert_eq!(app.ui.session().settings(), view);

    // another keyboard since: the Settings opened again look again, and the warning goes
    bus.bus().other_inputs = 1;
    app.ui.mark();
    app.ui.session().settings_opened();
    let view = app.until(
        "the warning gone",
        settings(|view| view.lock_out.is_empty()),
    );
    assert_eq!(view.lock_out_warning(), None);
    // and stays gone once the look has answered, which it has when the daemon has gone and come back
    let reopened = app.ui.seen().len();
    restarted(&mut app, &bus);
    let warned = app.ui.seen()[reopened..]
        .iter()
        .any(|event| matches!(event, Event::Settings(view) if view.lock_out_warning().is_some()));
    assert!(!warned, "another keyboard works, and the option warned");

    // back to one keyboard, then the option off: nothing to warn of
    bus.bus().other_inputs = 0;
    app.ui.mark();
    app.ui.session().settings_opened();
    app.until(
        "the warning again",
        settings(|view| view.lock_out_warning().is_some()),
    );
    app.ui.mark();
    app.ui.session().set(Setting::LockOnScreenLock, false);
    let view = app.until(
        "the option off",
        settings(|view| !view.settings.lock_on_screen_lock),
    );
    assert_eq!(view.lock_out_warning(), None);
    assert!(view.lock_out.is_empty(), "the answer is forgotten");
    drop(app);

    // without the Helper the option is not offered, on or not
    let bus = crate::common::bus(false, &["allow id 046d:c31c"]);
    bus.bus().other_inputs = 0;
    let home = Home::new();
    let mut app = Frontend::start(&home, &bus, Arc::new(FakeStore::default()));
    app.until("the protection state", |event| {
        matches!(event, Event::Protection(view) if view.shown.is_some()).then_some(())
    });
    app.ui.mark();
    app.ui.session().set(Setting::LockOnScreenLock, true);
    let view = app.until(
        "the option on",
        settings(|view| view.settings.lock_on_screen_lock),
    );
    assert!(!view.lock_offered);
    assert_eq!(view.lock_out_warning(), None);
}

/// The settings since the last mark that `wanted` takes.
fn settings(wanted: fn(&SettingsView) -> bool) -> impl Fn(&Event) -> Option<SettingsView> {
    move |event| match event {
        Event::Settings(view) if wanted(view) => Some(view.clone()),
        _ => None,
    }
}

/// The daemon goes and comes back, which is when the session hears whether the Helper is installed.
fn restarted(app: &mut Frontend, bus: &FakeBus) {
    app.ui.mark();
    bus.stop();
    app.until("the daemon gone", |event| {
        matches!(event, Event::Connection(state) if !state.is_connected()).then_some(())
    });
    app.ui.mark();
    bus.start();
    app.until("the daemon back", |event| {
        matches!(event, Event::Connection(State::Connected { .. })).then_some(())
    });
}

/// An app whose only keyboard is on USB, with the screen lock's option on and its warning shown.
fn warned(home: &Home, bus: &FakeBus) -> Frontend {
    bus.bus().other_inputs = 0;
    let mut app = Frontend::start(home, bus, Arc::new(FakeStore::default()));
    app.until("the option offered", settings(|view| view.lock_offered));
    app.ui.mark();
    app.ui.session().set(Setting::LockOnScreenLock, true);
    app.until(
        "the warning",
        settings(|view| view.lock_out_warning().is_some()),
    );
    app
}

#[test]
fn an_answer_that_comes_after_the_option_was_turned_off_is_dropped() {
    let bus = bus(true, &["allow id 046d:c31c"]);
    bus.bus().other_inputs = 0;
    let home = Home::new();
    let mut app = Frontend::start(&home, &bus, Arc::new(FakeStore::default()));
    app.until("the option offered", settings(|view| view.lock_offered));

    // on and off again before the look at what Locked would stop has answered
    app.ui.mark();
    app.ui.session().set(Setting::LockOnScreenLock, true);
    app.ui.session().set(Setting::LockOnScreenLock, false);
    app.until(
        "the option off",
        settings(|view| !view.settings.lock_on_screen_lock),
    );
    // by the time the daemon has gone and come back, the look has answered
    restarted(&mut app, &bus);
    let stale = app.ui.seen().iter().any(|event| {
        matches!(event, Event::Settings(view) if !view.settings.lock_on_screen_lock && !view.lock_out.is_empty())
    });
    assert!(!stale, "an option that is off was given what it would stop");
    assert_eq!(app.ui.session().settings().lock_out, Vec::<String>::new());
}

#[test]
fn the_helper_going_or_coming_during_a_look_leaves_what_the_option_needs() {
    let bus = bus(true, &["allow id 046d:c31c"]);
    let home = Home::new();
    let mut app = warned(&home, &bus);

    // the Helper goes while a look runs: the option is not offered, and its answer is not kept
    app.ui.session().settings_opened();
    bus.bus().helper = None;
    restarted(&mut app, &bus);
    let view = app.until("the option gone", settings(|view| !view.lock_offered));
    assert_eq!(view.lock_out, Vec::<String>::new());
    assert_eq!(view.lock_out_warning(), None);
    let kept = app.ui.seen().iter().any(|event| {
        matches!(event, Event::Settings(view) if !view.lock_offered && !view.lock_out.is_empty())
    });
    assert!(
        !kept,
        "an option that is not offered was given what it would stop"
    );

    // it comes back while the Settings look again: the session looks by itself and warns
    bus.bus().helper = Some(true);
    app.ui.session().settings_opened();
    restarted(&mut app, &bus);
    let view = app.until(
        "the warning again",
        settings(|view| view.lock_out_warning().is_some()),
    );
    assert!(view.lock_offered && view.settings.lock_on_screen_lock);
}

#[test]
fn the_settings_opened_without_the_daemon_warn_of_nothing_and_look_again_later() {
    let bus = bus(true, &["allow id 046d:c31c"]);
    let home = Home::new();
    let mut app = warned(&home, &bus);

    // the daemon is gone: the look fails, nothing is warned of and nothing waits
    app.ui.mark();
    bus.stop();
    app.until("the daemon gone", |event| {
        matches!(event, Event::Connection(state) if !state.is_connected()).then_some(())
    });
    app.ui.mark();
    app.ui.session().settings_opened();
    let view = app.until("no warning", settings(|view| view.lock_out.is_empty()));
    assert_eq!(view.lock_out_warning(), None);

    // it is back: the Settings opened again look again
    app.ui.mark();
    bus.start();
    app.until("the daemon back", |event| {
        matches!(event, Event::Connection(State::Connected { .. })).then_some(())
    });
    app.ui.mark();
    app.ui.session().settings_opened();
    app.until(
        "the warning again",
        settings(|view| view.lock_out_warning().is_some()),
    );
}

const fn read(view: &SettingsView, setting: Setting) -> bool {
    match setting {
        Setting::Autostart => view.settings.autostart,
        Setting::StartMinimized => view.settings.start_minimized,
        Setting::LockOnScreenLock => view.settings.lock_on_screen_lock,
    }
}
