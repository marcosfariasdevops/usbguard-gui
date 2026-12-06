//! The seam between the session and the desktop around the window (ADR 0024): one trait per part
//! (the status icon, notifications, the screen lock, autostart, the single instance with its
//! activation, the status an app that runs in the background shows, and the background name that
//! picks the one app per user session that runs the status icon, the notifications and the screen
//! lock). The session reaches the desktop only through these traits and never names a toolkit or a
//! bus interface; a frontend passes an implementation for each part it has, or none. [`system`] is
//! the default one, `usbguard_gui_core::desktop`'s `zbus` code (ADR 0008), which the KDE frontend
//! uses.
//!
//! A part tells the session what happened through the [`Report`] it is started with, from any
//! thread; the session calls the parts from its own thread, so no call may block.

#[cfg(any(test, feature = "fake"))]
pub mod fake;
mod system;

use std::sync::Arc;

use usbguard_gui_core::text::{self, Message};

pub use system::system;
pub use usbguard_gui_core::desktop::action::Action;
pub use usbguard_gui_core::desktop::{Look, MenuItem, Note, NoteAction};

/// What a part of the desktop tells the session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Heard {
    /// Whether the status icon is shown at all: a tray took it and draws it. It can come and go
    /// with the panel.
    StatusIconShown(bool),
    /// The status icon was clicked.
    StatusIconClicked,
    /// An item of the status icon's menu was chosen, by its key.
    MenuChosen(String),
    /// A notification's button (or its body, as `default`) was chosen.
    NotificationAction { key: String, action: String },
    /// Whether the screen is locked now.
    ScreenLocked(bool),
    /// Whether the desktop tells of the screen lock at all (ADR 0029). Said at the start and at
    /// each change; until it is said the lock is taken as available.
    ScreenLockAvailable(bool),
    /// Another launch asked for the window, with the activation token it was given, if any.
    Raise(Option<String>),
    /// An action of the desktop file was asked for, by another launch or on the bus (ADR 0033).
    Action(Action),
    /// The app that held the background name quit and the bus gave it to this one.
    BackgroundAcquired,
}

/// Where a part reports what it heard; callable from any thread. It may be called while the part
/// holds a lock of its own, so it must not block or call back into the part.
pub type Report = Arc<dyn Fn(Heard) + Send + Sync>;

/// The status icon: shows a state and a menu, reports a click, a chosen item and whether it is
/// shown at all.
pub trait StatusIcon: Send {
    /// Puts the icon up; from now on what happens to it goes to `report`.
    fn start(&mut self, report: Report);
    /// Shows the icon as `look` with `menu`.
    fn show(&mut self, look: Look, menu: Vec<MenuItem>);
}

/// Notifications: show one, replace it by its key, withdraw it, report an action.
pub trait Notifications: Send {
    /// From now on a chosen action goes to `report`.
    fn start(&mut self, report: Report);
    /// Shows `note` as the notification `key`, replacing an earlier one with that key.
    fn show(&mut self, key: &str, note: Note);
    /// Withdraws the notification `key`, if it is still shown.
    fn withdraw(&mut self, key: &str);
}

/// The screen lock: whether the screen is locked, as it changes.
pub trait ScreenLock: Send {
    /// Follows the lock; the state now and each change go to `report`.
    fn start(&mut self, report: Report);
}

/// Starting with the user's session.
pub trait Autostart: Send + Sync {
    /// Starts the app with the session (`on`) or not. It may block: the session calls it on a
    /// thread of its own.
    ///
    /// # Errors
    /// What went wrong, in the system's words.
    fn set(&self, on: bool) -> Result<(), String>;
}

/// One app per frontend identity: the first launch claims it, a later one asks the first to show
/// its window, or to do the action of the desktop file it was started for.
pub trait Instance: Send {
    /// Claims the app id, or hands `token` (the activation token this launch was given) and the
    /// `action` it is for, if any, to the app that holds it. Called once, by the frontend's
    /// `main`, before the session starts.
    fn claim(&mut self, token: Option<&str>, action: Option<Action>) -> Claim;
    /// From now on a raise or an action another launch asks for goes to `report`, those asked
    /// for since the claim first.
    fn start(&mut self, report: Report);
}

/// The status of an app that runs in the background, where the desktop lists such apps (GNOME's
/// Background Apps, through the Background portal in the Flatpak, ADR 0033).
pub trait BackgroundStatus: Send {
    /// Shows `status`, one line, in place of the one before.
    fn show(&mut self, status: &str);
}

/// The background name (ADR 0024): asked for once per run, queued behind the app that holds it,
/// never replacing it nor letting itself be replaced.
pub trait Background: Send {
    /// Asks for the name. Called once, by start-up, after the single instance was claimed.
    fn request(&mut self) -> Hold;
    /// From now on, the name coming to this app goes to `report` as [`Heard::BackgroundAcquired`].
    fn start(&mut self, report: Report);
}

/// What [`Background::request`] found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hold {
    /// This app holds the name: it runs the background part.
    Held,
    /// Another app holds it: this one opens its window only and waits in the queue.
    Queued,
    /// There is no name to hold (no session bus): this app runs the background part.
    Alone,
}

/// What [`Instance::claim`] found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Claim {
    /// This is the first: run.
    First,
    /// Another app was running and was asked to show its window, or to do the action: exit 0.
    Raised,
    /// Another app holds the id but did not answer: do not start a second one, exit 1.
    Unanswered,
    /// No single instance can be had (no session bus): run without one.
    Alone,
}

/// How a frontend writes a message for its desktop: its adapter (ADR 0026), which gives the words
/// of the status icon's menu and of the notifications the form its guidelines ask of each role.
pub type Words = fn(&Message) -> String;

/// The parts of the desktop a session runs with; a part that is `None` is not there (no status
/// icon, say), as on a desktop that does not offer it.
#[derive(Default)]
pub struct Desktop {
    /// The frontend's adapter for the words the session shows through the parts; `None` shows each
    /// message as the catalog finishes it.
    pub words: Option<Words>,
    pub status_icon: Option<Box<dyn StatusIcon>>,
    pub notifications: Option<Box<dyn Notifications>>,
    pub screen_lock: Option<Box<dyn ScreenLock>>,
    pub autostart: Option<Arc<dyn Autostart>>,
    pub instance: Option<Box<dyn Instance>>,
    pub background: Option<Box<dyn Background>>,
    pub background_status: Option<Box<dyn BackgroundStatus>>,
}

impl Desktop {
    /// `message` as the frontend writes it ([`Desktop::words`]).
    pub(crate) fn say(&self, message: &Message) -> String {
        self.words
            .map_or_else(|| text::show(message).text, |words| words(message))
    }

    /// Claims the single instance ([`Instance::claim`]); [`Claim::Alone`] without that part.
    pub fn claim(&mut self, token: Option<&str>, action: Option<Action>) -> Claim {
        self.instance
            .as_mut()
            .map_or(Claim::Alone, |instance| instance.claim(token, action))
    }

    /// Asks for the background name ([`Background::request`]); [`Hold::Alone`] without that part.
    pub fn request_background(&mut self) -> Hold {
        self.background
            .as_mut()
            .map_or(Hold::Alone, |background| background.request())
    }

    /// Starts the parts, each reporting to `report`: the single instance and the background name
    /// always, the background part's (the status icon, notifications, the screen lock) only when
    /// this app runs it (`background`).
    pub(crate) fn start(&mut self, report: &Report, background: bool) {
        if background {
            self.start_background(report);
        }
        if let Some(instance) = &mut self.instance {
            instance.start(Arc::clone(report));
        }
        if let Some(name) = &mut self.background {
            name.start(Arc::clone(report));
        }
    }

    /// Starts the background part's parts: at the start, or when this app takes it over.
    pub(crate) fn start_background(&mut self, report: &Report) {
        if let Some(icon) = &mut self.status_icon {
            icon.start(Arc::clone(report));
        }
        if let Some(notifications) = &mut self.notifications {
            notifications.start(Arc::clone(report));
        }
        if let Some(screen) = &mut self.screen_lock {
            screen.start(Arc::clone(report));
        }
    }
}
