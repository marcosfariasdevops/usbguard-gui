//! What the window and the session say to each other about the desktop around it, as a `QObject`:
//! the window reports whether it is shown, closed, and Quit chosen and confirmed; the session orders
//! it shown, hidden or raised, a device shown, a sentence said or Quit asked. The session itself
//! runs the status icon, its menu and the notifications through its desktop seam (ADR 0024) and
//! writes their words with this frontend's adapter (ADR 0026); this file only converts and forwards.

// why: clippy flags the boxed Rust struct in the code cxx-qt generates for the QObject, which is not ours to change
#![expect(
    clippy::unnecessary_box_returns,
    reason = "cxx-qt generates the boxed Rust struct of the QObject"
)]

use core::pin::Pin;

use cxx_qt::Threading;
use cxx_qt_lib::QString;
use usbguard_gui_session::{Event, Order};

use crate::text as words;
use crate::{platform, session};
use usbguard_gui_core::text::Message;

#[cxx_qt::bridge]
mod ffi {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        #[qobject]
        #[qml_element]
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

        /// Ask the user to confirm Quit, saying `text` beside the question.
        #[qsignal]
        fn confirm_quit(self: Pin<&mut DesktopShell>, text: &QString);

        /// Quit now with exit code `code`.
        #[qsignal]
        fn quit_now(self: Pin<&mut DesktopShell>, code: i32);

        /// Show the device `handle` on the Devices page. `ask`: `look` (only show it, with the
        /// window raised), `nothing` (the session acts on it now; the window is not raised) or
        /// `allowAlways` (raise the window and ask Allow always's question).
        #[qsignal]
        fn show_device(self: Pin<&mut DesktopShell>, handle: i32, ask: &QString);

        /// Say `text` in passing.
        #[qsignal]
        fn say(self: Pin<&mut DesktopShell>, text: &QString);

        /// What Paused does, before it is turned on.
        #[qinvokable]
        fn pause_explained(self: &DesktopShell) -> QString;

        /// Why protection could not be turned back on when the helper is missing, as a clause.
        #[qinvokable]
        fn helper_missing(self: &DesktopShell) -> QString;

        /// Whether the window is on screen now.
        #[qinvokable]
        fn window_shown(self: &DesktopShell, shown: bool);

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
pub struct DesktopShellRust;

impl ffi::DesktopShell {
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
    fn helper_missing(&self) -> QString {
        QString::from(words::show(&Message::HelperMissing).as_str())
    }

    // why: a QML invokable has to take self; the session it forwards to is the frontend's one
    #[expect(
        clippy::unused_self,
        reason = "a QML invokable has to take self; the session it forwards to is the frontend's one"
    )]
    fn window_shown(&self, shown: bool) {
        session::with(|session| session.window_shown(shown));
    }

    // why: as in window_shown
    #[expect(
        clippy::unused_self,
        reason = "a QML invokable has to take self; the session it forwards to is the frontend's one"
    )]
    fn window_closed(&self) {
        session::with(usbguard_gui_session::Session::window_closed);
    }

    // why: as in window_shown
    #[expect(
        clippy::unused_self,
        reason = "a QML invokable has to take self; the session it forwards to is the frontend's one"
    )]
    fn ask_quit(&self) {
        session::with(usbguard_gui_session::Session::quit);
    }

    // why: as in window_shown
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
                let text = words::show(&reason.message());
                self.confirm_quit(&QString::from(text.as_str()));
            }
            Order::Quit { code } => self.quit_now(code),
            Order::ShowDevice { handle, ask } => {
                let handle = i32::try_from(handle.0).unwrap_or(i32::MAX);
                self.show_device(handle, &QString::from(ask.key()));
            }
            Order::Say(message) => self.say(&QString::from(words::show(&message).as_str())),
        }
    }

    /// Runs on the GUI thread: one of the session's events about the desktop.
    fn heard(self: Pin<&mut Self>, event: Event) {
        if let Event::Window(order) = event {
            self.ordered(order);
        }
    }
}

/// Whether the shell takes `event`.
const fn heard(event: &Event) -> bool {
    matches!(event, Event::Window(_))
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
