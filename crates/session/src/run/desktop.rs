//! The session thread's side of the desktop seam: what the parts heard, what the frontend asks
//! them to show, the settings, the screen lock joined with "Locked while the screen is locked" for
//! the keeper, and the window's rules with the background part they depend on.

use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use usbguard_gui_core::store::{File, Problem, Settings};

use super::Inner;
use crate::Event;
use crate::desktop::{Desktop, Heard, Look, MenuItem, Note, Report};
use crate::settings::{self, Setting, SettingsView};
use crate::window::{Order, Window};

/// What the session thread keeps of the desktop and the settings.
pub struct Outside {
    /// The rules of the window, and what they go by.
    pub(super) window: Window,
    /// How long the start waits for a status icon.
    icon_wait: Duration,
    /// When that wait is over, while it runs.
    icon_at: Option<Instant>,
    /// The parts of the desktop the session runs with.
    desktop: Desktop,
    /// Where they report, for the parts started when this app takes over the background part.
    report: Report,
    /// What the status icon was last asked to show, kept while queued for the take-over.
    icon_shown: Option<(Look, Vec<MenuItem>)>,
    settings: File<Settings>,
    /// The settings as last sent, for a frontend that asks before the event arrives.
    view: Arc<Mutex<SettingsView>>,
    /// Whether the screen is locked, as the screen lock part last said.
    screen_locked: bool,
}

impl Outside {
    pub const fn new(
        window: Window,
        icon_wait: Duration,
        desktop: Desktop,
        report: Report,
        settings: File<Settings>,
        view: Arc<Mutex<SettingsView>>,
    ) -> Self {
        Self {
            window,
            icon_wait,
            icon_at: None,
            desktop,
            report,
            icon_shown: None,
            settings,
            view,
            screen_locked: false,
        }
    }

    /// When the wait for a status icon is over, while it runs.
    pub const fn icon_due(&self) -> Option<Instant> {
        self.icon_at
    }
}

impl Inner {
    /// The first run writes the default settings and turns autostart on; then the settings are
    /// shown, the keeper learns whether Locked follows the screen lock, and the window shows or,
    /// started with the session to stay out of sight, waits for a status icon.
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
        let minimized = self.outside.settings.value().start_minimized;
        if let Some(order) = self.outside.window.start(minimized) {
            self.order(order);
        }
        if self.outside.window.waiting() {
            self.outside.icon_at = Some(Instant::now() + self.outside.icon_wait);
        }
    }

    /// Tells the frontend what to do with its window or the app.
    pub(super) fn order(&self, order: Order) {
        self.emit(Event::Window(order));
    }

    /// The wait for a status icon is over at `now`: with none shown, the window shows after all.
    pub(super) fn icon_waited(&mut self, now: Instant) {
        if self.outside.icon_at.is_some_and(|at| at <= now) {
            self.outside.icon_at = None;
            if let Some(order) = self.outside.window.waited() {
                log::info!("no status icon appeared: showing the window");
                self.order(order);
            }
        }
    }

    /// The bus gave this app the background name: it starts the status icon, the notifications
    /// and the screen lock, and the close rule follows them from now on.
    fn take_over(&mut self) {
        if self.outside.window.background() {
            return;
        }
        log::info!("the app that ran in the background quit: this one does now");
        self.outside.window.acquired();
        let report = Arc::clone(&self.outside.report);
        self.outside.desktop.start_background(&report);
        // the icon shows what the frontend asked for while this app waited, not a blank one
        if let Some((look, menu)) = self.outside.icon_shown.take()
            && let Some(icon) = &mut self.outside.desktop.status_icon
        {
            icon.show(look, menu);
        }
        self.emit(Event::Background);
    }

    /// Takes in what a part of the desktop heard.
    pub(super) fn heard(&mut self, heard: Heard) {
        match heard {
            Heard::StatusIconShown(shown) => {
                log::info!(
                    "status icon {}",
                    if shown { "shown" } else { "not available" }
                );
                self.outside.window.icon(shown);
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
            Heard::Raise(token) => self.order(Order::Raise { token }),
            Heard::BackgroundAcquired => self.take_over(),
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

    /// Shows the status icon, from the app that runs in the background only; another one keeps
    /// what it would show, for when it takes over.
    pub(super) fn show_status_icon(&mut self, look: Look, menu: Vec<MenuItem>) {
        if !self.outside.window.background() {
            self.outside.icon_shown = Some((look, menu));
            return;
        }
        if let Some(icon) = &mut self.outside.desktop.status_icon {
            icon.show(look, menu);
        }
    }

    /// Shows a notification, from the app that runs in the background only: another one shows it.
    pub(super) fn notify(&mut self, key: &str, note: Note) {
        if !self.outside.window.background() {
            return;
        }
        if let Some(notifications) = &mut self.outside.desktop.notifications {
            notifications.show(key, note);
        }
    }

    pub(super) fn withdraw(&mut self, key: &str) {
        if !self.outside.window.background() {
            return;
        }
        if let Some(notifications) = &mut self.outside.desktop.notifications {
            notifications.withdraw(key);
        }
    }
}
