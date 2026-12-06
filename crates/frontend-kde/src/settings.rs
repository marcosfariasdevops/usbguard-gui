//! The app's settings as a `QObject` for the Settings page. The session reads and writes them
//! (ADR 0009, ADR 0024), turns autostart on or off and joins "Locked while the screen is locked"
//! with the screen lock; this file shows what it says and forwards each change.

// why: clippy flags the boxed Rust struct in the code cxx-qt generates for the QObject, which is not ours to change
#![expect(
    clippy::unnecessary_box_returns,
    reason = "cxx-qt generates the boxed Rust struct of the QObject"
)]

use core::pin::Pin;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use usbguard_gui_core::text::Message;
use usbguard_gui_session::{Event, Session, Setting, SettingsView};

use crate::session;
use crate::text as words;

#[cxx_qt::bridge]
mod ffi {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        /// The options of the Settings page. `startMinimizedUsable` and `lockUsable` say whether those two can
        /// be changed, `lockOffered` whether Locked while the screen is locked is shown at all, `lockNote` what it
        /// does or why it cannot work here (ADR 0029) and `lockOutWarning` that it would stop the only keyboards
        /// or mice (empty when there is nothing to warn of), all as the session says. `problem` is empty, or
        /// `unreadable`, `newer` or `unwritable` when the settings file is not used (`problemText` says why, in
        /// words).
        #[qobject]
        #[qml_element]
        #[qproperty(bool, autostart, READ, NOTIFY)]
        #[qproperty(bool, start_minimized, READ, NOTIFY)]
        #[qproperty(bool, lock_on_screen_lock, READ, NOTIFY)]
        #[qproperty(bool, start_minimized_usable, READ, NOTIFY)]
        #[qproperty(bool, lock_usable, READ, NOTIFY)]
        #[qproperty(QString, lock_note, READ, NOTIFY)]
        #[qproperty(bool, lock_offered, READ, NOTIFY)]
        #[qproperty(QString, lock_out_warning, READ, NOTIFY)]
        #[qproperty(QString, problem, READ, NOTIFY)]
        #[qproperty(QString, problem_text, READ, NOTIFY)]
        type AppSettings = super::AppSettingsRust;

        /// Changes one option, by its property name, and saves it.
        #[qinvokable]
        fn change(self: &AppSettings, name: &QString, on: bool);

        /// The Settings page opened: the session looks again at what its options need.
        #[qinvokable]
        fn opened(self: &AppSettings);
    }

    impl cxx_qt::Threading for AppSettings {}
    impl cxx_qt::Initialize for AppSettings {}
}

// why: one flag per option of the page, as the QObject's properties are
#[expect(
    clippy::struct_excessive_bools,
    reason = "each option of the Settings page is a property of the QObject"
)]
#[derive(Default)]
pub struct AppSettingsRust {
    autostart: bool,
    start_minimized: bool,
    lock_on_screen_lock: bool,
    start_minimized_usable: bool,
    lock_usable: bool,
    lock_note: QString,
    lock_offered: bool,
    lock_out_warning: QString,
    problem: QString,
    problem_text: QString,
}

/// The setting a property of the page names.
fn setting(name: &str) -> Option<Setting> {
    match name {
        "autostart" => Some(Setting::Autostart),
        "startMinimized" => Some(Setting::StartMinimized),
        "lockOnScreenLock" => Some(Setting::LockOnScreenLock),
        _ => None,
    }
}

impl ffi::AppSettings {
    // why: a QML invokable has to take self; the change goes to the session, which answers with the settings
    #[expect(
        clippy::unused_self,
        reason = "a QML invokable has to take self; the session it forwards to is the frontend's one"
    )]
    fn change(&self, name: &QString, on: bool) {
        let name = name.to_string();
        match setting(&name) {
            Some(setting) => session::with(|session| session.set(setting, on)),
            None => log::warn!("unknown setting: {name}"),
        }
    }

    // why: a QML invokable has to take self; the session it forwards to is the frontend's one
    #[expect(
        clippy::unused_self,
        reason = "a QML invokable has to take self; the session it forwards to is the frontend's one"
    )]
    fn opened(&self) {
        session::with(Session::settings_opened);
    }

    /// Shows the values this run uses and why the file is not used, if it is not.
    fn show(mut self: Pin<&mut Self>, view: &SettingsView) {
        let path = view
            .path
            .as_ref()
            .map_or_else(String::new, |p| p.display().to_string());
        let (key, text) = view.problem.as_ref().map_or_else(
            || (QString::default(), QString::default()),
            |p| {
                let words = words::show(&Message::settings_problem(p, &path));
                (QString::from(p.key()), QString::from(words.as_str()))
            },
        );
        let mut rust = self.as_mut().rust_mut();
        rust.autostart = view.settings.autostart;
        rust.start_minimized = view.settings.start_minimized;
        rust.lock_on_screen_lock = view.settings.lock_on_screen_lock;
        rust.start_minimized_usable = view.start_minimized_usable();
        rust.lock_usable = view.lock_usable();
        rust.lock_note = QString::from(words::show(&view.lock_note()).as_str());
        rust.lock_offered = view.lock_offered;
        rust.lock_out_warning = QString::from(
            view.lock_out_warning()
                .as_ref()
                .map_or_default(words::show)
                .as_str(),
        );
        rust.problem = key;
        rust.problem_text = text;
        self.as_mut().autostart_changed();
        self.as_mut().start_minimized_changed();
        self.as_mut().lock_on_screen_lock_changed();
        self.as_mut().start_minimized_usable_changed();
        self.as_mut().lock_usable_changed();
        self.as_mut().lock_note_changed();
        self.as_mut().lock_offered_changed();
        self.as_mut().lock_out_warning_changed();
        self.as_mut().problem_changed();
        self.problem_text_changed();
    }
}

impl cxx_qt::Initialize for ffi::AppSettings {
    fn initialize(mut self: Pin<&mut Self>) {
        session::start(self.qt_thread());
        // the window reads them as it is built, before the session's first event arrives
        let mut now = None;
        session::with(|session| now = Some(Session::settings(session)));
        if let Some(view) = now {
            self.as_mut().show(&view);
        }
        let object = self.qt_thread();
        session::listen(move |event| {
            if let Event::Settings(view) = event {
                let view = view.clone();
                // why: a failed queue means the object is gone, and nobody is left to tell
                object.queue(move |object| object.show(&view)).ok();
            }
        });
    }
}
