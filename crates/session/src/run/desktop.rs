//! The session thread's side of the desktop seam: what the parts heard, what the frontend asks
//! them to show, the settings, and the screen lock joined with "Locked while the screen is locked"
//! for the keeper.

use std::sync::{Arc, Mutex, PoisonError};
use std::thread;

use usbguard_gui_core::store::{File, Problem, Settings};

use super::Inner;
use crate::Event;
use crate::desktop::{Desktop, Heard, Look, MenuItem, Note};
use crate::settings::{self, Setting, SettingsView};

/// What the session thread keeps of the desktop and the settings.
pub struct Outside {
    /// The parts of the desktop the session runs with.
    desktop: Desktop,
    settings: File<Settings>,
    /// The settings as last sent, for a frontend that asks before the event arrives.
    view: Arc<Mutex<SettingsView>>,
    /// Whether the screen is locked, as the screen lock part last said.
    screen_locked: bool,
}

impl Outside {
    pub const fn new(
        desktop: Desktop,
        settings: File<Settings>,
        view: Arc<Mutex<SettingsView>>,
    ) -> Self {
        Self {
            desktop,
            settings,
            view,
            screen_locked: false,
        }
    }
}

impl Inner {
    /// The first run writes the default settings and turns autostart on; then the settings are
    /// shown and the keeper learns whether Locked follows the screen lock.
    pub(super) fn start_desktop(&mut self) {
        let opened = self.outside.settings.problem().cloned();
        if opened.is_none() && !self.outside.settings.existed() {
            let defaults = self.outside.settings.value().clone();
            let saved = self.outside.settings.save(defaults);
            self.autostart(self.outside.settings.value().autostart);
            self.show_settings(saved.err());
        } else {
            self.show_settings(opened);
        }
        self.screen();
    }

    /// Takes in what a part of the desktop heard.
    pub(super) fn heard(&mut self, heard: Heard) {
        match heard {
            Heard::StatusIconShown(shown) => {
                log::info!(
                    "status icon {}",
                    if shown { "shown" } else { "not available" }
                );
                self.emit(Event::StatusIcon(shown));
            }
            Heard::StatusIconClicked => self.emit(Event::StatusIconClicked),
            Heard::MenuChosen(key) => self.emit(Event::MenuChosen(key)),
            Heard::NotificationAction { key, action } => {
                self.emit(Event::NotificationAction { key, action });
            }
            Heard::ScreenLocked(locked) => {
                self.outside.screen_locked = locked;
                // the frontend hears it before what the keeper makes of it
                self.emit(Event::ScreenLocked(locked));
                self.screen();
            }
            Heard::Raise(token) => self.emit(Event::Raise { token }),
        }
    }

    /// Tells the keeper whether the screen is locked and whether Locked follows it (#16).
    fn screen(&mut self) {
        let enabled = self.outside.settings.value().lock_on_screen_lock;
        let notices = self
            .keeper
            .screen(self.outside.screen_locked, enabled, self.clock.now());
        self.kept(notices);
    }

    pub(super) fn change_setting(&mut self, setting: Setting, on: bool) {
        let mut value = self.outside.settings.value().clone();
        settings::change(&mut value, setting, on);
        if setting == Setting::Autostart {
            self.autostart(on);
        }
        let saved = self.outside.settings.save(value);
        self.show_settings(saved.err());
        self.screen();
    }

    /// Sends the settings this run uses, and why the file is not used, if it is not.
    fn show_settings(&self, problem: Option<Problem>) {
        if let Some(problem) = &problem {
            log::warn!(
                "settings not saved: {}: {}",
                problem.key(),
                problem.detail()
            );
        }
        let view = SettingsView::of(&self.outside.settings, problem);
        *self
            .outside
            .view
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = view.clone();
        self.emit(Event::Settings(view));
    }

    /// Starts with the session or stops, on a thread of its own: the part may block.
    fn autostart(&self, on: bool) {
        let Some(autostart) = self.outside.desktop.autostart.as_ref().map(Arc::clone) else {
            return;
        };
        let spawned = thread::Builder::new()
            .name("usbguard-autostart".to_owned())
            .spawn(move || match autostart.set(on) {
                Ok(()) => log::info!("autostart {}", if on { "on" } else { "off" }),
                Err(error) => log::warn!("cannot change autostart: {error}"),
            });
        if let Err(error) = spawned {
            log::warn!("cannot change autostart: {error}");
        }
    }

    pub(super) fn show_status_icon(&mut self, look: Look, menu: Vec<MenuItem>) {
        if let Some(icon) = &mut self.outside.desktop.status_icon {
            icon.show(look, menu);
        }
    }

    pub(super) fn notify(&mut self, key: &str, note: Note) {
        if let Some(notifications) = &mut self.outside.desktop.notifications {
            notifications.show(key, note);
        }
    }

    pub(super) fn withdraw(&mut self, key: &str) {
        if let Some(notifications) = &mut self.outside.desktop.notifications {
            notifications.withdraw(key);
        }
    }
}
