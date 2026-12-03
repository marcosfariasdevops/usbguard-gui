//! Recent activity (#27) as a `QObject` for the Activity page. The session (ADR 0024) writes the
//! log and decides when an entry is written; this file shows what it hands over, with the JSON the
//! page reads, and forwards Clear.

// why: clippy flags the boxed Rust struct in the code cxx-qt generates for the QObject, which is not ours to change
#![expect(
    clippy::unnecessary_box_returns,
    reason = "cxx-qt generates the boxed Rust struct of the QObject"
)]

use core::pin::Pin;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use usbguard_gui_core::activity;
use usbguard_gui_session::{ActivityView, Event, Session};

use crate::session;

#[cxx_qt::bridge]
mod ffi {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        /// The recent activity, newest first, as JSON `[{time, device, port, event}]`
        /// (`usbguard_gui_core::activity::to_json`); `count` is how many there are.
        /// `problem` is empty, or `unreadable`, `newer` or `unwritable` when the file is not used
        /// (`problemDetail` says why, `path` where).
        #[qobject]
        #[qml_element]
        #[qproperty(QString, entries, READ, NOTIFY)]
        #[qproperty(i32, count, READ, NOTIFY)]
        #[qproperty(QString, problem, READ, NOTIFY)]
        #[qproperty(QString, problem_detail, READ, NOTIFY)]
        #[qproperty(QString, path, READ, NOTIFY)]
        type ActivityLog = super::ActivityLogRust;

        /// Forgets every entry.
        #[qinvokable]
        fn clear(self: &ActivityLog);
    }

    impl cxx_qt::Initialize for ActivityLog {}
    impl cxx_qt::Threading for ActivityLog {}
}

pub struct ActivityLogRust {
    entries: QString,
    count: i32,
    problem: QString,
    problem_detail: QString,
    path: QString,
}

impl Default for ActivityLogRust {
    fn default() -> Self {
        Self {
            entries: QString::from("[]"),
            count: 0,
            problem: QString::default(),
            problem_detail: QString::default(),
            path: QString::default(),
        }
    }
}

impl ffi::ActivityLog {
    // why: a Qt invokable has to take self; the session answers with the empty log
    #[expect(
        clippy::unused_self,
        reason = "a Qt invokable has to take self; the session answers with the empty log"
    )]
    fn clear(&self) {
        session::with(Session::clear_activity);
    }

    /// Shows the log as the session has it.
    fn show(mut self: Pin<&mut Self>, view: &ActivityView) {
        let (problem, problem_detail) = view
            .problem
            .as_ref()
            .map_or_else(Default::default, |p| (p.key().to_owned(), p.detail()));
        let path = view
            .path
            .as_ref()
            .map_or_else(String::new, |p| p.display().to_string());
        let mut rust = self.as_mut().rust_mut();
        rust.entries = QString::from(activity::to_json(&view.entries).as_str());
        rust.count = i32::try_from(view.entries.len()).unwrap_or(i32::MAX);
        rust.problem = QString::from(problem.as_str());
        rust.problem_detail = QString::from(problem_detail.as_str());
        rust.path = QString::from(path.as_str());
        self.as_mut().entries_changed();
        self.as_mut().count_changed();
        self.as_mut().problem_changed();
        self.as_mut().problem_detail_changed();
        self.path_changed();
    }
}

impl cxx_qt::Initialize for ffi::ActivityLog {
    fn initialize(self: Pin<&mut Self>) {
        let object = self.qt_thread();
        session::listen(move |event| {
            if let Event::Activity(view) = event {
                let view = view.clone();
                // why: a failed queue means the object is gone, and nobody is left to tell
                object.queue(move |object| object.show(&view)).ok();
            }
        });
    }
}
