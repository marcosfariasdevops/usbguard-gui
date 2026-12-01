//! The desktop around the window as a `QObject`: the tray icon and its menu, notifications and the
//! screen lock, from `usbguard_gui_core::desktop` on its own thread, its events queued onto the GUI
//! thread. The QML writes every text and hands it over as JSON (ADR 0006, ADR 0008); this file only
//! converts and forwards.

// why: clippy flags the boxed Rust struct in the code cxx-qt generates for the QObject, which is not ours to change
#![allow(clippy::unnecessary_box_returns)]

use core::pin::Pin;
use std::sync::Mutex;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use usbguard_gui_core::desktop::{self, Desktop, Event, autostart};
use zbus::Connection;

/// The session bus connection that owns the app id, from `main` to the object that serves on it.
static INSTANCE: Mutex<Option<Connection>> = Mutex::new(None);

/// Keeps the connection that owns the app id (see `desktop::instance::claim`) for the desktop thread.
pub fn keep(conn: Connection) {
    // why: nothing panics while holding the lock, so it is never poisoned; if it were, the data is still plain
    *INSTANCE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(conn);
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
    desktop: Option<Desktop>,
}

impl Default for DesktopShellRust {
    fn default() -> Self {
        Self {
            tray_available: false,
            screen_locked: false,
            autostarted: std::env::args().any(|arg| arg == autostart::FLAG),
            desktop: None,
        }
    }
}

impl ffi::DesktopShell {
    fn set_tray(&self, look: &QString, menu: &QString) {
        let (Some(desktop), Ok(look), Ok(menu)) = (
            self.rust().desktop.as_ref(),
            desktop::parse_look(&look.to_string()).map_err(|e| log::error!("tray look: {e}")),
            desktop::parse_menu(&menu.to_string()).map_err(|e| log::error!("tray menu: {e}")),
        ) else {
            return;
        };
        desktop.tray(look, menu);
    }

    fn notify(&self, key: &QString, note: &QString) {
        let Some(desktop) = self.rust().desktop.as_ref() else {
            return;
        };
        match desktop::parse_note(&note.to_string()) {
            Ok(note) => desktop.notify(&key.to_string(), note),
            Err(error) => log::error!("notification: {error}"),
        }
    }

    fn close_notification(&self, key: &QString) {
        if let Some(desktop) = self.rust().desktop.as_ref() {
            desktop.close(&key.to_string());
        }
    }

    /// Runs on the GUI thread, queued by the desktop thread.
    fn heard(self: Pin<&mut Self>, event: Event) {
        match event {
            Event::TrayAvailable(shown) => {
                log::info!("tray {}", if shown { "shown" } else { "not available" });
                self.set_tray_available(shown);
            }
            Event::Activated => self.activated(),
            Event::Triggered(key) => self.triggered(&QString::from(key.as_str())),
            Event::NotificationAction { key, action } => {
                self.notification_action(
                    &QString::from(key.as_str()),
                    &QString::from(action.as_str()),
                );
            }
            Event::ScreenLocked(locked) => self.set_screen_locked(locked),
            Event::Raise(token) => {
                if !token.is_empty() {
                    // why: Qt's Wayland platform reads the token from the environment as the window asks to be
                    // activated, on this (the GUI) thread; nothing else reads or writes this variable
                    unsafe { std::env::set_var("XDG_ACTIVATION_TOKEN", token) };
                }
                self.raise_requested();
            }
        }
    }
}

impl cxx_qt::Initialize for ffi::DesktopShell {
    fn initialize(mut self: Pin<&mut Self>) {
        let gui = self.qt_thread();
        // why: as in keep
        let owner = INSTANCE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        let desktop = Desktop::start(owner, move |event| {
            // why: a failed queue means the object is gone, and nobody is left to tell
            gui.queue(move |object| object.heard(event)).ok();
        });
        self.as_mut().rust_mut().desktop = Some(desktop);
    }
}
