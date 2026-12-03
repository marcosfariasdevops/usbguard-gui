//! The desktop around the window as a `QObject`: the tray icon and its menu, notifications and the
//! screen lock, which the session reaches through its desktop seam (ADR 0024); what the desktop
//! heard comes back as the session's events, queued onto the GUI thread. It also carries what the
//! window reports to the session (closed, Quit chosen and confirmed) and the session's orders back. The QML writes the tray's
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
use usbguard_gui_core::desktop;
use usbguard_gui_session::{Event, Order, QuitReason};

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
        /// `screenLocked`: the session's screen is locked now.
        #[qobject]
        #[qml_element]
        #[qproperty(bool, screen_locked)]
        type DesktopShell = super::DesktopShellRust;

        /// Show the window and bring it to the front: at the start, after the wait for a tray, or
        /// for a question that needs it.
        #[qsignal]
        fn show_window(self: Pin<&mut DesktopShell>);

        /// Hide the window: the app keeps running in the background.
        #[qsignal]
        fn hide_window(self: Pin<&mut DesktopShell>);

        /// Another launch asked for the window.
        #[qsignal]
        fn raise_requested(self: Pin<&mut DesktopShell>);

        /// Ask the user to confirm Quit; `minutes` Paused has left, 0 when it is not on.
        #[qsignal]
        fn confirm_quit(self: Pin<&mut DesktopShell>, minutes: i32);

        /// Quit now with exit code `code`.
        #[qsignal]
        fn quit_now(self: Pin<&mut DesktopShell>, code: i32);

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

        /// The user closed the window; the session answers hide or quit.
        #[qinvokable]
        fn window_closed(self: &DesktopShell);

        /// The user chose Quit; the session answers with the question.
        #[qinvokable]
        fn ask_quit(self: &DesktopShell);

        /// The user confirmed Quit.
        #[qinvokable]
        fn quit_confirmed(self: &DesktopShell);
    }

    impl cxx_qt::Threading for DesktopShell {}
    impl cxx_qt::Initialize for DesktopShell {}
}

#[derive(Default)]
pub struct DesktopShellRust {
    screen_locked: bool,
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

    // why: as in set_tray
    #[expect(
        clippy::unused_self,
        reason = "a QML invokable has to take self; the session it forwards to is the frontend's one"
    )]
    fn window_closed(&self) {
        session::with(usbguard_gui_session::Session::window_closed);
    }

    // why: as in set_tray
    #[expect(
        clippy::unused_self,
        reason = "a QML invokable has to take self; the session it forwards to is the frontend's one"
    )]
    fn ask_quit(&self) {
        session::with(usbguard_gui_session::Session::quit);
    }

    // why: as in set_tray
    #[expect(
        clippy::unused_self,
        reason = "a QML invokable has to take self; the session it forwards to is the frontend's one"
    )]
    fn quit_confirmed(&self) {
        session::with(usbguard_gui_session::Session::quit_confirmed);
    }

    /// Runs on the GUI thread: what the session says to do with the window or the app.
    fn ordered(self: Pin<&mut Self>, order: Order) {
        match order {
            Order::Show => self.show_window(),
            Order::Hide => self.hide_window(),
            Order::Raise { token } => {
                // the token is the frontend's to apply: Qt hands it to the compositor
                if let Some(token) = token {
                    platform::set_activation_token(&token);
                }
                self.raise_requested();
            }
            Order::ConfirmQuit(reason) => {
                let minutes = match reason {
                    QuitReason::Paused { minutes } => i32::try_from(minutes).unwrap_or(i32::MAX),
                    QuitReason::Plain => 0,
                };
                self.confirm_quit(minutes);
            }
            Order::Quit { code } => self.quit_now(code),
        }
    }

    /// Runs on the GUI thread: one of the session's events about the desktop.
    fn heard(self: Pin<&mut Self>, event: Event) {
        match event {
            Event::StatusIconClicked => self.activated(),
            Event::MenuChosen(key) => self.triggered(&QString::from(key.as_str())),
            Event::NotificationAction { key, action } => {
                self.notification_action(
                    &QString::from(key.as_str()),
                    &QString::from(action.as_str()),
                );
            }
            Event::ScreenLocked(locked) => self.set_screen_locked(locked),
            Event::Window(order) => self.ordered(order),
            _ => {}
        }
    }
}

/// Whether the shell takes `event`.
const fn heard(event: &Event) -> bool {
    matches!(
        event,
        Event::StatusIconClicked
            | Event::MenuChosen(_)
            | Event::NotificationAction { .. }
            | Event::ScreenLocked(_)
            | Event::Window(_)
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
