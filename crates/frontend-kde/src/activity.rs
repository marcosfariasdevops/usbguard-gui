//! Recent activity (#27) as a `QObject` for the Activity page. The session (ADR 0024) writes the
//! log and decides when an entry is written; this file shows what it hands over, as the list the
//! page reads (`variant.rs`), and forwards Clear.

// why: clippy flags the boxed Rust struct in the code cxx-qt generates for the QObject, which is not ours to change
#![expect(
    clippy::unnecessary_box_returns,
    reason = "cxx-qt generates the boxed Rust struct of the QObject"
)]

use core::pin::Pin;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{QString, QVariant};
use usbguard_gui_core::activity::Entry;
use usbguard_gui_core::text::Message as Words;
use usbguard_gui_session::{ActivityView, Event, Session};

use crate::keys;
use crate::session;
use crate::text as words;
use crate::variant::{list, list_of};

#[cxx_qt::bridge]
mod ffi {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qvariant.h");
        type QVariant = cxx_qt_lib::QVariant;
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        /// The recent activity, newest first, as a JS array of
        /// `{time, device, port, event, eventText}` (`activity::Entry` in `variant.rs`); `count` is how many there are.
        /// `problem` is empty, or `unreadable`, `newer` or `unwritable` when the file is not used
        /// (`problemText` says why, in words).
        #[qobject]
        #[qml_element]
        #[qproperty(QVariant, entries, READ, NOTIFY)]
        #[qproperty(i32, count, READ, NOTIFY)]
        #[qproperty(QString, problem, READ, NOTIFY)]
        #[qproperty(QString, problem_text, READ, NOTIFY)]
        type ActivityLog = super::ActivityLogRust;

        /// Forgets every entry.
        #[qinvokable]
        fn clear(self: &ActivityLog);

        /// The accessible name of the entry at `index` of `entries`, with `time` as the page writes when it was.
        #[qinvokable]
        fn accessible_name(self: &ActivityLog, index: i32, time: &QString) -> QString;
    }

    impl cxx_qt::Initialize for ActivityLog {}
    impl cxx_qt::Threading for ActivityLog {}
}

pub struct ActivityLogRust {
    entries: QVariant,
    /// The entries as `entries` lists them, newest first, for their accessible names.
    shown: Vec<Entry>,
    count: i32,
    problem: QString,
    problem_text: QString,
}

impl Default for ActivityLogRust {
    fn default() -> Self {
        Self {
            entries: list(std::iter::empty()),
            shown: Vec::new(),
            count: 0,
            problem: QString::default(),
            problem_text: QString::default(),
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

    fn accessible_name(&self, index: i32, time: &QString) -> QString {
        usize::try_from(index)
            .ok()
            .and_then(|at| self.rust().shown.get(at))
            .map_or_else(QString::default, |entry| {
                QString::from(
                    words::show(&Words::activity_accessible(entry, &time.to_string())).as_str(),
                )
            })
    }

    /// Shows the log as the session has it.
    fn show(mut self: Pin<&mut Self>, view: &ActivityView) {
        let path = view
            .path
            .as_ref()
            .map_or_else(String::new, |p| p.display().to_string());
        let (problem, problem_text) = view.problem.as_ref().map_or_else(Default::default, |p| {
            (
                keys::store_problem(p).to_owned(),
                words::show(&Words::activity_problem(p, &path)),
            )
        });
        let mut rust = self.as_mut().rust_mut();
        rust.entries = list_of(view.entries.iter().rev());
        rust.shown = view.entries.iter().rev().cloned().collect();
        rust.count = i32::try_from(view.entries.len()).unwrap_or(i32::MAX);
        rust.problem = QString::from(problem.as_str());
        rust.problem_text = QString::from(problem_text.as_str());
        self.as_mut().entries_changed();
        self.as_mut().count_changed();
        self.as_mut().problem_changed();
        self.problem_text_changed();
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
