//! Recent activity (#27) as a `QObject` for the Activity page. The entries are
//! `usbguard_gui_core::activity`; this file converts and forwards.
//!
//! The log lives in this module, not in the page or the object: [`record`] may be called from any
//! thread while the window is closed and only the tray runs, and the object, when there is one,
//! shows what was recorded.

// why: clippy flags the boxed Rust struct in the code cxx-qt generates for the QObject, which is not ours to change
#![allow(clippy::unnecessary_box_returns)]

use core::pin::Pin;
use std::sync::{Mutex, MutexGuard};

use cxx_qt::{CxxQtThread, CxxQtType, Threading};
use cxx_qt_lib::QString;
use usbguard_gui_core::activity::{Entry, Log, activity_path};
use usbguard_gui_core::store::Problem;

static LOG: Mutex<Option<Log>> = Mutex::new(None);
static LINK: Mutex<Option<CxxQtThread<ffi::ActivityLog>>> = Mutex::new(None);

/// The log, opened on first use.
fn log() -> MutexGuard<'static, Option<Log>> {
    // why: nothing panics while holding the lock, so it is never poisoned; if it were, the data is still plain
    let mut log = LOG
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if log.is_none() {
        let opened = Log::open(activity_path());
        if let Some(problem) = opened.problem() {
            log::warn!("activity file: {}: {}", problem.key(), problem.detail());
        }
        *log = Some(opened);
    }
    log
}

fn link() -> Option<CxxQtThread<ffi::ActivityLog>> {
    // why: as above
    LINK.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
}

fn changed() {
    if let Some(object) = link() {
        // why: a failed queue means the object is gone, and nobody is left to tell
        object.queue(ffi::ActivityLog::show).ok();
    }
}

/// Runs on any thread: adds an entry, and writes it. A file that cannot be written is logged and
/// shown on the page; the entry stays until the app quits.
pub fn record(entry: Entry) {
    if let Some(Err(problem)) = log().as_mut().map(|log| log.record(entry)) {
        log::warn!(
            "activity not saved: {}: {}",
            problem.key(),
            problem.detail()
        );
    }
    changed();
}

#[cxx_qt::bridge]
mod ffi {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        /// The recent activity, newest first, as JSON `[{time, device, port, event}]`
        /// (`usbguard_gui_core::activity::Log::to_json`); `count` is how many there are.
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
        fn clear(self: Pin<&mut ActivityLog>);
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
    fn clear(self: Pin<&mut Self>) {
        if let Some(Err(problem)) = log().as_mut().map(Log::clear) {
            log::warn!(
                "activity not saved: {}: {}",
                problem.key(),
                problem.detail()
            );
        }
        self.show();
    }

    /// Shows what the log holds now.
    fn show(mut self: Pin<&mut Self>) {
        let (entries, count, problem, path) = match log().as_ref() {
            Some(log) => (
                log.to_json(),
                log.entries().len(),
                log.problem().cloned(),
                log.path().map(|p| p.display().to_string()),
            ),
            None => ("[]".to_owned(), 0, None, None),
        };
        let (key, detail) = problem.map_or_else(
            || (QString::default(), QString::default()),
            |p: Problem| (QString::from(p.key()), QString::from(p.detail().as_str())),
        );
        let mut rust = self.as_mut().rust_mut();
        rust.entries = QString::from(entries.as_str());
        rust.count = i32::try_from(count).unwrap_or(i32::MAX);
        rust.problem = key;
        rust.problem_detail = detail;
        rust.path = QString::from(path.unwrap_or_default().as_str());
        self.as_mut().entries_changed();
        self.as_mut().count_changed();
        self.as_mut().problem_changed();
        self.as_mut().problem_detail_changed();
        self.path_changed();
    }
}

impl cxx_qt::Initialize for ffi::ActivityLog {
    fn initialize(mut self: Pin<&mut Self>) {
        *LINK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(self.qt_thread());
        self.as_mut().show();
    }
}
