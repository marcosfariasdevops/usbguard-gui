//! The app's settings as a `QObject` for the Settings page, from `usbguard_gui_core::store`
//! (ADR 0009). Each change is saved at once; a file this version does not use is reported and never
//! written. Turning autostart on or off also writes the autostart entry or asks the Background
//! portal, off the GUI thread.

// why: clippy flags the boxed Rust struct in the code cxx-qt generates for the QObject, which is not ours to change
#![allow(clippy::unnecessary_box_returns)]

use core::pin::Pin;
use std::thread;

use cxx_qt::CxxQtType;
use cxx_qt_lib::QString;
use usbguard_gui_core::desktop::autostart;
use usbguard_gui_core::store::{File, Problem, Settings, settings_path};

#[cxx_qt::bridge]
mod ffi {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        /// The options of the Settings page. `problem` is empty, or `unreadable`, `newer` or
        /// `unwritable` when the settings file is not used (`problemDetail` says why, `path` where).
        #[qobject]
        #[qml_element]
        #[qproperty(bool, autostart, READ, NOTIFY)]
        #[qproperty(bool, start_minimized, READ, NOTIFY)]
        #[qproperty(bool, lock_on_screen_lock, READ, NOTIFY)]
        #[qproperty(QString, problem, READ, NOTIFY)]
        #[qproperty(QString, problem_detail, READ, NOTIFY)]
        #[qproperty(QString, path, READ, CONSTANT)]
        type AppSettings = super::AppSettingsRust;

        /// Changes one option, by its property name, and saves it.
        #[qinvokable]
        fn change(self: Pin<&mut AppSettings>, name: &QString, on: bool);
    }

    impl cxx_qt::Initialize for AppSettings {}
}

pub struct AppSettingsRust {
    autostart: bool,
    start_minimized: bool,
    lock_on_screen_lock: bool,
    problem: QString,
    problem_detail: QString,
    path: QString,
    file: File<Settings>,
}

impl Default for AppSettingsRust {
    fn default() -> Self {
        let file = File::<Settings>::open(settings_path());
        let value = file.value().clone();
        Self {
            autostart: value.autostart,
            start_minimized: value.start_minimized,
            lock_on_screen_lock: value.lock_on_screen_lock,
            problem: QString::default(),
            problem_detail: QString::default(),
            path: QString::from(
                file.path()
                    .map_or_default(|p| p.display().to_string())
                    .as_str(),
            ),
            file,
        }
    }
}

/// Starts with the session or stops, on a thread of its own: the portal call blocks.
fn apply_autostart(on: bool) {
    let spawned = thread::Builder::new()
        .name("usbguard-autostart".to_owned())
        .spawn(move || match autostart::apply(on) {
            Ok(()) => log::info!("autostart {}", if on { "on" } else { "off" }),
            Err(error) => log::warn!("cannot change autostart: {error}"),
        });
    if let Err(error) = spawned {
        log::warn!("cannot change autostart: {error}");
    }
}

impl ffi::AppSettings {
    fn change(mut self: Pin<&mut Self>, name: &QString, on: bool) {
        let mut value = self.rust().file.value().clone();
        match name.to_string().as_str() {
            "autostart" => {
                value.autostart = on;
                apply_autostart(on);
            }
            "startMinimized" => value.start_minimized = on,
            "lockOnScreenLock" => value.lock_on_screen_lock = on,
            other => {
                log::warn!("unknown setting: {other}");
                return;
            }
        }
        let saved = self.as_mut().rust_mut().file.save(value);
        self.as_mut().show(saved.err());
    }

    /// Shows the values this run uses and why the file is not used, if it is not.
    fn show(mut self: Pin<&mut Self>, problem: Option<Problem>) {
        let value = self.rust().file.value().clone();
        if let Some(problem) = &problem {
            log::warn!(
                "settings not saved: {}: {}",
                problem.key(),
                problem.detail()
            );
        }
        let (key, detail) = problem.map_or_else(
            || (QString::default(), QString::default()),
            |p| (QString::from(p.key()), QString::from(p.detail().as_str())),
        );
        let mut rust = self.as_mut().rust_mut();
        rust.autostart = value.autostart;
        rust.start_minimized = value.start_minimized;
        rust.lock_on_screen_lock = value.lock_on_screen_lock;
        rust.problem = key;
        rust.problem_detail = detail;
        self.as_mut().autostart_changed();
        self.as_mut().start_minimized_changed();
        self.as_mut().lock_on_screen_lock_changed();
        self.as_mut().problem_changed();
        self.problem_detail_changed();
    }
}

impl cxx_qt::Initialize for ffi::AppSettings {
    fn initialize(mut self: Pin<&mut Self>) {
        let opened = self.rust().file.problem().cloned();
        if opened.is_none() && !self.rust().file.existed() {
            // the first run: autostart is on by default, so the entry is made now
            let defaults = self.rust().file.value().clone();
            let on = defaults.autostart;
            let saved = self.as_mut().rust_mut().file.save(defaults);
            apply_autostart(on);
            self.show(saved.err());
        } else {
            self.show(opened);
        }
    }
}
