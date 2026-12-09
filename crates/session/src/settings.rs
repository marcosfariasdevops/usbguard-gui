//! The app's settings (ADR 0009), read and written by the session: a frontend shows them and asks
//! for a change; the session saves it, turns autostart on or off through the desktop seam, and
//! joins "Locked while the screen is locked" with the screen lock it hears.

use std::path::PathBuf;

use usbguard_gui_core::store::{File, Problem, Settings};
use usbguard_gui_core::text::Message;
use usbguard_gui_core::text::pages::{self, Page, ports_settings};

/// One setting a frontend changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Setting {
    /// Start with the session.
    Autostart,
    /// When started with the session, stay out of sight.
    StartMinimized,
    /// Switch to Locked while the screen is locked.
    LockOnScreenLock,
}

/// The settings this run uses, and why the file is not used, if it is not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingsView {
    pub settings: Settings,
    pub problem: Option<Problem>,
    /// The settings file, for a sentence that names it.
    pub path: Option<PathBuf>,
    /// Whether the desktop tells of the screen lock, so that Locked while the screen is locked can
    /// work (ADR 0029). A frontend shows the setting as unavailable, with
    /// `ports_settings::Fixed::LockUnavailable` as the reason, when it is not.
    pub screen_lock_available: bool,
    /// Whether the Helper answers `ReadState`, which the screen lock's hold needs (ADR 0025): an
    /// older Helper does not, and then Locked while the screen is locked cannot work. Taken as
    /// true until the Helper has been asked.
    pub helper_keeps_state: bool,
    /// Whether Locked while the screen is locked is offered at all: only with the Helper installed, since the
    /// switch happens behind the lock screen, where nobody can answer a password prompt. A frontend shows the
    /// option, its note and its warning only then.
    pub lock_offered: bool,
    /// The only keyboards or mice that work now, which Locked would stop as they are next plugged in; none when
    /// another one would keep working. The session asks when the option is turned on and when a frontend opens
    /// its Settings ([`crate::Session::settings_opened`]), shows none while it looks, and forgets the answer when the
    /// option changes: an answer that comes after the option was turned off is dropped.
    pub lock_out: Vec<String>,
}

impl SettingsView {
    pub(crate) fn of(file: &File<Settings>, problem: Option<Problem>) -> Self {
        Self {
            settings: file.value().clone(),
            problem,
            path: file.path().map(std::path::Path::to_path_buf),
            screen_lock_available: true,
            helper_keeps_state: true,
            lock_offered: false,
            lock_out: Vec::new(),
        }
    }

    /// Whether the session asks what Locked would stop: only for an option that is offered and on.
    pub(crate) const fn asks_lock_out(&self) -> bool {
        self.lock_offered && self.settings.lock_on_screen_lock
    }

    /// The warning under Locked while the screen is locked that it would stop the only keyboards or mice;
    /// `None` while the option is off or not offered, and when another keyboard or mouse would keep working.
    #[must_use]
    pub fn lock_out_warning(&self) -> Option<Message> {
        (self.asks_lock_out() && !self.lock_out.is_empty()).then(|| {
            Message::Page(Page::PortsSettings(ports_settings::Page::LockOut {
                names: self.lock_out.clone(),
            }))
        })
    }

    /// Whether "stay out of sight when started with the session" can be changed: it says how the session's start
    /// goes, so it means something only while the app starts with the session.
    #[must_use]
    pub const fn start_minimized_usable(&self) -> bool {
        self.settings.autostart
    }

    /// Whether Locked while the screen is locked can work here: the desktop tells of the screen lock and the
    /// Helper keeps the lock for it.
    const fn lock_works(&self) -> bool {
        self.screen_lock_available && self.helper_keeps_state
    }

    /// Whether the switch of Locked while the screen is locked can be changed: where it can work, and also while
    /// it is on, since turning it off is the way out of a lock kept after its source went.
    #[must_use]
    pub const fn lock_usable(&self) -> bool {
        self.lock_works() || self.settings.lock_on_screen_lock
    }

    /// What is said under Locked while the screen is locked: what it does, or why it cannot work here.
    #[must_use]
    pub const fn lock_note(&self) -> Message {
        Message::Fixed(pages::Fixed::PortsSettings(
            if !self.screen_lock_available {
                ports_settings::Fixed::LockUnavailable
            } else if self.helper_keeps_state {
                ports_settings::Fixed::LockNote
            } else {
                ports_settings::Fixed::LockHelperOld
            },
        ))
    }
}

/// `settings` with `setting` turned `on` or off.
pub(crate) const fn change(settings: &mut Settings, setting: Setting, on: bool) {
    match setting {
        Setting::Autostart => settings.autostart = on,
        Setting::StartMinimized => settings.start_minimized = on,
        Setting::LockOnScreenLock => settings.lock_on_screen_lock = on,
    }
}

#[cfg(test)]
mod tests {
    use usbguard_gui_core::store::Settings;
    use usbguard_gui_core::text::Message;
    use usbguard_gui_core::text::pages::{self, ports_settings::Fixed};

    use super::SettingsView;

    /// A view where everything works and both options are on, for a test to change.
    fn view() -> SettingsView {
        SettingsView {
            settings: Settings {
                autostart: true,
                lock_on_screen_lock: true,
                ..Settings::default()
            },
            problem: None,
            path: None,
            screen_lock_available: true,
            helper_keeps_state: true,
            lock_offered: true,
            lock_out: Vec::new(),
        }
    }

    const fn note(fixed: Fixed) -> Message {
        Message::Fixed(pages::Fixed::PortsSettings(fixed))
    }

    #[test]
    fn staying_out_of_sight_goes_with_starting_with_the_session() {
        let mut view = view();
        assert!(view.start_minimized_usable());
        view.settings.autostart = false;
        assert!(!view.start_minimized_usable());
    }

    #[test]
    fn the_lock_switch_is_usable_where_it_works_and_to_turn_it_off() {
        let mut off = view();
        off.settings.lock_on_screen_lock = false;
        assert!(off.lock_usable());
        for (available, keeps) in [(false, true), (true, false), (false, false)] {
            let mut view = view();
            view.screen_lock_available = available;
            view.helper_keeps_state = keeps;
            // on, where it cannot work: off is the way out
            assert!(view.lock_usable(), "{available} {keeps}");
            view.settings.lock_on_screen_lock = false;
            assert!(!view.lock_usable(), "{available} {keeps}");
        }
    }

    #[test]
    fn the_lock_out_warning_shows_for_an_option_that_is_offered_and_on_and_names_devices() {
        let mut view = view();
        assert_eq!(view.lock_out_warning(), None, "another keyboard works");
        view.lock_out = vec!["Keyboard".into(), "Mouse".into()];
        assert_eq!(
            view.lock_out_warning(),
            Some(Message::Page(pages::Page::PortsSettings(
                pages::ports_settings::Page::LockOut {
                    names: vec!["Keyboard".into(), "Mouse".into()]
                }
            )))
        );
        assert!(view.asks_lock_out());
        view.lock_offered = false;
        assert_eq!(view.lock_out_warning(), None, "no Helper: not offered");
        assert!(!view.asks_lock_out());
        view.lock_offered = true;
        view.settings.lock_on_screen_lock = false;
        assert_eq!(view.lock_out_warning(), None, "the option is off");
        assert!(!view.asks_lock_out());
    }

    #[test]
    fn the_lock_note_says_what_it_does_or_why_it_cannot_work() {
        let mut view = view();
        assert_eq!(view.lock_note(), note(Fixed::LockNote));
        view.helper_keeps_state = false;
        assert_eq!(view.lock_note(), note(Fixed::LockHelperOld));
        // the desktop comes first: without it a newer Helper would not help
        view.screen_lock_available = false;
        assert_eq!(view.lock_note(), note(Fixed::LockUnavailable));
    }
}
