//! The app's settings (ADR 0009), read and written by the session: a frontend shows them and asks
//! for a change; the session saves it, turns autostart on or off through the desktop seam, and
//! joins "Locked while the screen is locked" with the screen lock it hears.

use std::path::PathBuf;

use usbguard_gui_core::store::{File, Problem, Settings};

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
}

impl SettingsView {
    pub(crate) fn of(file: &File<Settings>, problem: Option<Problem>) -> Self {
        Self {
            settings: file.value().clone(),
            problem,
            path: file.path().map(std::path::Path::to_path_buf),
            screen_lock_available: true,
            helper_keeps_state: true,
        }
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
