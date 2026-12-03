//! The desktop around the window as a `QObject`: the tray icon and its menu, notifications and the
//! screen lock, which the session reaches through its desktop seam (ADR 0024); what the desktop
//! heard comes back as the session's events, queued onto the GUI thread. The QML writes the tray's
//! look and menu and the notifications and hands them over as JSON (ADR 0008); this file only
//! converts and forwards.

// why: clippy flags the boxed Rust struct in the code cxx-qt generates for the QObject, which is not ours to change
#![expect(
    clippy::unnecessary_box_returns,
    reason = "cxx-qt generates the boxed Rust struct of the QObject"
)]

use core::pin::Pin;

use cxx_qt::Threading;
use cxx_qt_lib::QString;
use usbguard_gui_core::desktop::{self, autostart};
use usbguard_gui_session::Event;

use crate::text as words;
use crate::{platform, session};
use usbguard_gui_core::protection::Protection;
use usbguard_gui_core::text::Message;

/// What the tray shows: a protection state, or why it cannot.
enum Shown {
    Protection(Protection),
    Failed,
    NotConnected,
}

/// The state the tray's QML names by key; any other key is not connected.
fn shown_state(key: &str) -> Shown {
    match key {
        "protected" => Shown::Protection(Protection::Protected),
        "locked" => Shown::Protection(Protection::Locked),
        "paused" => Shown::Protection(Protection::Paused),
        "custom" => Shown::Protection(Protection::Custom),
        "failed" => Shown::Failed,
        _ => Shown::NotConnected,
    }
}

#[cxx_qt::bridge]
mod ffi {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        /// `trayAvailable`: a tray shows the icon, so closing the window keeps the app running.
        /// `screenLocked`: the session's screen is locked now. `autostarted`: the session started the
        /// app (`--autostart`), so it may stay in the tray.
        #[qobject]
        #[qml_element]
        #[qproperty(bool, tray_available)]
        #[qproperty(bool, screen_locked)]
        #[qproperty(bool, autostarted, READ, CONSTANT)]
        type DesktopShell = super::DesktopShellRust;

        /// Another launch asked for the window.
        #[qsignal]
        fn raise_requested(self: Pin<&mut DesktopShell>);

        /// The tray icon was clicked.
        #[qsignal]
        fn activated(self: Pin<&mut DesktopShell>);

        /// A tray menu item was chosen.
        #[qsignal]
        fn triggered(self: Pin<&mut DesktopShell>, key: &QString);

        /// A notification's button was chosen.
        #[qsignal]
        fn notification_action(self: Pin<&mut DesktopShell>, key: &QString, action: &QString);

        /// Shows the tray icon as `look` (JSON `{icon, title, tooltip, attention}`) with `menu` (a JSON
        /// array of `{key, label, icon, enabled, checked, separator, children}`).
        #[qinvokable]
        fn set_tray(self: &DesktopShell, look: &QString, menu: &QString);

        /// Shows `note` (JSON `{title, body, icon, actions: [{key, label}], urgent}`) as the
        /// notification `key`, replacing an earlier one with that key.
        #[qinvokable]
        fn notify(self: &DesktopShell, key: &QString, note: &QString);

        /// The protection state `state` (`protected`, `locked`, `paused`, `custom`, `failed` or
        /// `notConnected`) in words, with how long Paused has left (`left`, or empty).
        #[qinvokable]
        fn protection_name(self: &DesktopShell, state: &QString, left: &QString) -> QString;

        /// What the protection state `state` means, for a tooltip; for `failed`, that the Helper tries again.
        #[qinvokable]
        fn protection_hint(self: &DesktopShell, state: &QString, left: &QString) -> QString;

        /// What Paused does, before it is turned on.
        #[qinvokable]
        fn pause_explained(self: &DesktopShell) -> QString;

        /// What quitting while Paused means, with the `minutes` it has left.
        #[qinvokable]
        fn quit_while_paused(self: &DesktopShell, minutes: i32) -> QString;

        /// That Paused has ended; `late` when it ended while the app was not running.
        #[qinvokable]
        fn paused_ended(self: &DesktopShell, late: bool) -> QString;

        /// Withdraws the notification `key`.
        #[qinvokable]
        fn close_notification(self: &DesktopShell, key: &QString);
    }

    impl cxx_qt::Threading for DesktopShell {}
    impl cxx_qt::Initialize for DesktopShell {}
}

pub struct DesktopShellRust {
    tray_available: bool,
    screen_locked: bool,
    autostarted: bool,
}

impl Default for DesktopShellRust {
    fn default() -> Self {
        Self {
            tray_available: false,
            screen_locked: false,
            autostarted: std::env::args().any(|arg| arg == autostart::FLAG),
        }
    }
}

impl ffi::DesktopShell {
    // why: a QML invokable has to take self; the session it forwards to is the frontend's one
    #[expect(
        clippy::unused_self,
        reason = "a QML invokable has to take self; the session it forwards to is the frontend's one"
    )]
    fn set_tray(&self, look: &QString, menu: &QString) {
        let (Ok(look), Ok(menu)) = (
            desktop::parse_look(&look.to_string()).map_err(|e| log::error!("tray look: {e}")),
            desktop::parse_menu(&menu.to_string()).map_err(|e| log::error!("tray menu: {e}")),
        ) else {
            return;
        };
        session::with(|session| session.show_status_icon(look, menu));
    }

    // why: as in set_tray
    #[expect(
        clippy::unused_self,
        reason = "a QML invokable has to take self; the session it forwards to is the frontend's one"
    )]
    fn notify(&self, key: &QString, note: &QString) {
        match desktop::parse_note(&note.to_string()) {
            Ok(note) => session::with(|session| session.notify(&key.to_string(), note)),
            Err(error) => log::error!("notification: {error}"),
        }
    }

    // why: a QML invokable has to take self, though the words are the same for every shell
    #[expect(
        clippy::unused_self,
        reason = "a QML invokable has to take self, though the words are the same for every shell"
    )]
    fn protection_name(&self, state: &QString, left: &QString) -> QString {
        let left = left.to_string();
        let message = match shown_state(&state.to_string()) {
            Shown::Protection(protection) => Message::ProtectionName { protection, left },
            Shown::Failed => Message::ProtectionFailed,
            Shown::NotConnected => Message::ProtectionNotConnected,
        };
        QString::from(words::show(&message).as_str())
    }

    // why: a QML invokable has to take self, though the words are the same for every shell
    #[expect(
        clippy::unused_self,
        reason = "a QML invokable has to take self, though the words are the same for every shell"
    )]
    fn protection_hint(&self, state: &QString, left: &QString) -> QString {
        let left = left.to_string();
        let message = match shown_state(&state.to_string()) {
            Shown::Protection(protection) => Message::ProtectionHint { protection, left },
            Shown::Failed => Message::ProtectionEndFailedHint,
            Shown::NotConnected => Message::ProtectionNotConnectedHint,
        };
        QString::from(words::show(&message).as_str())
    }

    // why: a QML invokable has to take self, though the words are the same for every shell
    #[expect(
        clippy::unused_self,
        reason = "a QML invokable has to take self, though the words are the same for every shell"
    )]
    fn pause_explained(&self) -> QString {
        QString::from(words::show(&Message::PauseExplained).as_str())
    }

    // why: a QML invokable has to take self, though the words are the same for every shell
    #[expect(
        clippy::unused_self,
        reason = "a QML invokable has to take self, though the words are the same for every shell"
    )]
    fn quit_while_paused(&self, minutes: i32) -> QString {
        let minutes = u64::try_from(minutes).unwrap_or_default();
        QString::from(words::show(&Message::QuitWhilePaused { minutes }).as_str())
    }

    // why: a QML invokable has to take self, though the words are the same for every shell
    #[expect(
        clippy::unused_self,
        reason = "a QML invokable has to take self, though the words are the same for every shell"
    )]
    fn paused_ended(&self, late: bool) -> QString {
        QString::from(words::show(&Message::PausedEnded { late }).as_str())
    }

    // why: as in set_tray
    #[expect(
        clippy::unused_self,
        reason = "a QML invokable has to take self; the session it forwards to is the frontend's one"
    )]
    fn close_notification(&self, key: &QString) {
        session::with(|session| session.withdraw(&key.to_string()));
    }

    /// Runs on the GUI thread: one of the session's events about the desktop.
    fn heard(self: Pin<&mut Self>, event: Event) {
        match event {
            Event::StatusIcon(shown) => self.set_tray_available(shown),
            Event::StatusIconClicked => self.activated(),
            Event::MenuChosen(key) => self.triggered(&QString::from(key.as_str())),
            Event::NotificationAction { key, action } => {
                self.notification_action(
                    &QString::from(key.as_str()),
                    &QString::from(action.as_str()),
                );
            }
            Event::ScreenLocked(locked) => self.set_screen_locked(locked),
            Event::Raise { token } => {
                // the token is the frontend's to apply: Qt hands it to the compositor
                if let Some(token) = token {
                    platform::set_activation_token(&token);
                }
                self.raise_requested();
            }
            _ => {}
        }
    }
}

/// Whether the shell takes `event`.
const fn heard(event: &Event) -> bool {
    matches!(
        event,
        Event::StatusIcon(_)
            | Event::StatusIconClicked
            | Event::MenuChosen(_)
            | Event::NotificationAction { .. }
            | Event::ScreenLocked(_)
            | Event::Raise { .. }
    )
}

impl cxx_qt::Initialize for ffi::DesktopShell {
    fn initialize(self: Pin<&mut Self>) {
        let object = self.qt_thread();
        session::listen(move |event| {
            if heard(event) {
                let event = event.clone();
                // why: a failed queue means the object is gone, and nobody is left to tell
                object.queue(move |object| object.heard(event)).ok();
            }
        });
        session::start(self.qt_thread());
    }
}
