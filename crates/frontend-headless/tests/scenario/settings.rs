//! Settings: each one changed through the session, shown back, kept in the settings file and read
//! again when the app starts again; Autostart goes through the desktop seam.

use std::sync::Arc;

use usbguard_gui_session::desktop::Heard;
use usbguard_gui_session::fake::{FakeStore, Shown};
use usbguard_gui_session::{Event, Setting};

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
    assert_eq!(app.ui.session().settings(), first);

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

const fn read(view: &usbguard_gui_session::SettingsView, setting: Setting) -> bool {
    match setting {
        Setting::Autostart => view.settings.autostart,
        Setting::StartMinimized => view.settings.start_minimized,
        Setting::LockOnScreenLock => view.settings.lock_on_screen_lock,
    }
}
