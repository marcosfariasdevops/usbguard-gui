//! The session thread's side of the desktop seam: what the parts heard, what the frontend asks
//! them to show, the settings, the screen lock joined with "Locked while the screen is locked" for
//! the keeper, and the window's rules with the background part they depend on.

use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use usbguard_gui_core::store::{File, Problem, Settings};

use super::Inner;
use super::action::Asked;
use super::notes::Notes;
use super::tray::Tray;
use crate::Event;
use crate::desktop::{Desktop, Heard, Note, Report};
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
    /// What the status icon shows and offers.
    pub(super) tray: Tray,
    /// The notifications shown and the devices acted on from them.
    pub(super) notes: Notes,
    /// The action of the desktop file that waits for the state to be known.
    pub(super) asked: Asked,
    settings: File<Settings>,
    /// The settings as last sent, for a frontend that asks before the event arrives.
    view: Arc<Mutex<SettingsView>>,
    /// Whether the screen is locked, as the screen lock part last said.
    screen_locked: bool,
    /// Whether the screen lock part says the desktop tells of the lock (ADR 0029).
    screen_lock_available: bool,
    /// Whether the Helper answered `ReadState` the last time it was asked.
    helper_keeps_state: bool,
    /// What the last look at what Locked would stop answered, for the settings' warning.
    lock_out: Vec<String>,
}

impl Outside {
    pub fn new(
        window: Window,
        icon_wait: Duration,
        action_wait: Duration,
        desktop: Desktop,
        report: Report,
        settings: File<Settings>,
        view: Arc<Mutex<SettingsView>>,
    ) -> Self {
        Self {
            asked: Asked::new(window.action(), action_wait),
            window,
            icon_wait,
            icon_at: None,
            desktop,
            report,
            tray: Tray::default(),
            notes: Notes::default(),
            settings,
            view,
            screen_locked: false,
            screen_lock_available: true,
            helper_keeps_state: true,
            lock_out: Vec::new(),
        }
    }

    /// When the wait for a status icon is over, while it runs.
    pub const fn icon_due(&self) -> Option<Instant> {
        self.icon_at
    }

    /// Whether the screen is locked, as the screen lock part last said.
    pub const fn screen_locked(&self) -> bool {
        self.screen_locked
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
        // a part that does not run tells nothing of the lock: it is not offered
        self.outside.screen_lock_available =
            self.outside.desktop.screen_lock.is_some() && self.outside.window.background();
        self.show_settings_facts();
        self.screen();
        if !self.outside.window.background() {
            // another app deals with what Paused let in; this one only shows the state
            let notices = self.keeper.background(false, self.clock.now());
            self.kept(notices);
        }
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
        self.outside.screen_lock_available = self.outside.desktop.screen_lock.is_some();
        self.show_settings_facts();
        // the icon shows the state now, not a blank one, and the desktop lists it with its status
        self.outside.tray.taken_over();
        self.show_tray();
        self.emit(Event::Background);
        // an ended hold no app dealt with is dealt with now, as at a start (ADR 0025)
        let notices = self.keeper.background(true, self.clock.now());
        self.kept(notices);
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
            Heard::StatusIconClicked => {
                let order = self.outside.window.toggle();
                self.order(order);
            }
            Heard::MenuChosen(key) => self.menu_chosen(&key),
            Heard::NotificationAction { key, action } => self.note_action(&key, &action),
            Heard::ScreenLocked(locked) => {
                log::info!(
                    "the screen is {}",
                    if locked { "locked" } else { "unlocked" }
                );
                self.outside.screen_locked = locked;
                // the frontend hears it before what the keeper makes of it
                self.emit(Event::ScreenLocked(locked));
                self.screen();
            }
            Heard::ScreenLockAvailable(available) => {
                // a lock that is not followed does not count as a part that runs
                self.outside.screen_lock_available =
                    available && self.outside.desktop.screen_lock.is_some();
                self.show_settings_facts();
            }
            Heard::Raise(token) => self.order(Order::Raise { token }),
            Heard::Action(action) => self.desktop_action(action),
            Heard::BackgroundAcquired => self.take_over(),
        }
    }

    /// Takes in whether the Helper answers `ReadState`, and sends the settings again when that changed.
    pub(super) fn helper_keeps_state(&mut self, keeps: bool) {
        if !keeps {
            log::info!(
                "the Helper does not answer ReadState: Locked while the screen is locked cannot work"
            );
        }
        self.outside.helper_keeps_state = keeps;
        self.show_settings_facts();
    }

    /// Takes in what Locked would stop, as the look the settings asked for answered. An answer for an option that
    /// is off or gone since is dropped, and one that another look was asked for since is looked at again.
    pub(super) fn lock_out_checked(&mut self, names: Vec<String>, again: bool) {
        if !self.settings_view().asks_lock_out() {
            return;
        }
        if again {
            self.check_lock_out();
            return;
        }
        self.outside.lock_out = names;
        self.show_settings_facts();
    }

    /// The settings were opened in a frontend, the option changed, or the Helper came or went: looks at what Locked
    /// would stop, for an option that is offered and on, and forgets the last answer either way.
    pub(super) fn look_at_lock_out(&mut self) {
        // what the last look said is not shown while a new one runs
        self.outside.lock_out.clear();
        self.show_settings_facts();
        // an answer still on its way for an option that is off or gone is dropped when it comes
        if self.settings_view().asks_lock_out() {
            self.check_lock_out();
        }
    }

    /// The settings as last sent.
    fn settings_view(&self) -> SettingsView {
        self.outside
            .view
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// The settings with what the session knows beside the file: what the screen lock needs, whether its option
    /// is offered and what it would stop.
    fn with_facts(&self, mut view: SettingsView) -> SettingsView {
        view.screen_lock_available = self.outside.screen_lock_available;
        view.helper_keeps_state = self.outside.helper_keeps_state;
        view.lock_offered = self.helper_installed();
        view.lock_out.clone_from(&self.outside.lock_out);
        view
    }

    /// Sends the settings again with what the session knows beside the file, when that changed.
    pub(super) fn show_settings_facts(&self) {
        let changed = {
            let mut view = self
                .outside
                .view
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let new = self.with_facts(view.clone());
            let changed = *view != new;
            *view = new;
            changed.then(|| view.clone())
        };
        if let Some(view) = changed {
            self.emit(Event::Settings(view));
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
        if setting == Setting::LockOnScreenLock {
            // the answer was for the option as it was
            self.outside.lock_out.clear();
        }
        self.show_settings(saved.err());
        self.screen();
        if setting == Setting::LockOnScreenLock {
            // turned on, it looks; turned off, an answer still on its way is forgotten
            self.look_at_lock_out();
        }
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
        let view = self.with_facts(SettingsView::of(&self.outside.settings, problem));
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

    /// Whether this app shows the status icon and the notifications: it runs the background part.
    pub(super) const fn runs_background(&self) -> bool {
        self.outside.window.background()
    }

    /// `message` as the frontend writes it.
    pub(super) fn say(&self, message: &usbguard_gui_core::text::Message) -> String {
        self.outside.desktop.say(message)
    }

    /// Shows a notification, from the app that runs in the background only: another one shows it.
    pub(super) fn notify(&mut self, key: &str, note: Note) {
        if !self.runs_background() {
            return;
        }
        if let Some(notifications) = &mut self.outside.desktop.notifications {
            notifications.show(key, note);
        }
    }

    pub(super) fn withdraw(&mut self, key: &str) {
        if !self.runs_background() {
            return;
        }
        if let Some(notifications) = &mut self.outside.desktop.notifications {
            notifications.withdraw(key);
        }
    }

    /// Shows `status` where the desktop lists the apps that run in the background, from the app
    /// that runs the background part only: one that only shows its window is no such app.
    pub(super) fn show_background_status(&mut self, status: &str) {
        if !self.runs_background() {
            return;
        }
        if let Some(part) = &mut self.outside.desktop.background_status {
            part.show(status);
        }
    }

    /// Shows the status icon as `look` with `menu`, from the app that runs in the background only.
    pub(super) fn show_status_icon(
        &mut self,
        look: usbguard_gui_core::desktop::Look,
        menu: Vec<usbguard_gui_core::desktop::MenuItem>,
    ) {
        if !self.runs_background() {
            return;
        }
        if let Some(icon) = &mut self.outside.desktop.status_icon {
            icon.show(look, menu);
        }
    }
}
