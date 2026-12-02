//! Recent activity (#27) as a `QObject` for the Activity page. The entries are
//! `usbguard_gui_core::activity`; this file converts and forwards.
//!
//! One thread owns the log: [`record`] and the page's Clear send it a message and return, so the
//! GUI thread never reads or writes the file (ADR 0009's atomic write and its rules for a file
//! that cannot be read are `core`'s). After each change the thread makes the JSON the page reads
//! and queues it to the object, if there is one; the page's list is built from it only while the
//! page is open.

// why: clippy flags the boxed Rust struct in the code cxx-qt generates for the QObject, which is not ours to change
#![expect(
    clippy::unnecessary_box_returns,
    reason = "cxx-qt generates the boxed Rust struct of the QObject"
)]

use core::pin::Pin;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Mutex, OnceLock};
use std::thread;

use cxx_qt::{CxxQtThread, CxxQtType, Threading};
use cxx_qt_lib::QString;
use usbguard_gui_core::activity::{Entry, Log, activity_path};

static LINK: Mutex<Option<CxxQtThread<ffi::ActivityLog>>> = Mutex::new(None);
static WRITER: OnceLock<Sender<Message>> = OnceLock::new();

enum Message {
    Record(Entry),
    Clear,
    /// Send the object what the log holds now.
    Show,
}

/// What the page shows: the log as the writer thread read it.
struct Snapshot {
    entries: String,
    count: i32,
    problem: String,
    problem_detail: String,
    path: String,
}

impl Snapshot {
    fn of(log: &Log) -> Self {
        let (problem, problem_detail) = log
            .problem()
            .map_or_else(Default::default, |p| (p.key().to_owned(), p.detail()));
        Self {
            entries: log.to_json(),
            count: i32::try_from(log.entries().len()).unwrap_or(i32::MAX),
            problem,
            problem_detail,
            path: log
                .path()
                .map_or_else(String::new, |p| p.display().to_string()),
        }
    }
}

fn link() -> Option<CxxQtThread<ffi::ActivityLog>> {
    // why: nothing panics while holding the lock, so it is never poisoned; if it were, the data is still plain
    LINK.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
}

/// The writer thread: it opens the log, then does what it is told, in order, until the app ends.
fn run(messages: &std::sync::mpsc::Receiver<Message>) {
    let mut log = Log::open(activity_path());
    if let Some(problem) = log.problem() {
        log::warn!("activity file: {}: {}", problem.key(), problem.detail());
    }
    for message in messages {
        let done = match message {
            Message::Record(entry) => log.record(entry),
            Message::Clear => log.clear(),
            Message::Show => Ok(()),
        };
        if let Err(problem) = done {
            log::warn!(
                "activity not saved: {}: {}",
                problem.key(),
                problem.detail()
            );
        }
        if let Some(object) = link() {
            let snapshot = Snapshot::of(&log);
            // why: a failed queue means the object is gone, and nobody is left to tell
            object.queue(move |object| object.show(&snapshot)).ok();
        }
    }
}

fn send(message: Message) {
    let writer = WRITER.get_or_init(|| {
        let (sender, receiver) = channel();
        let spawned = thread::Builder::new()
            .name("usbguard-activity".to_owned())
            .spawn(move || run(&receiver));
        if let Err(error) = spawned {
            log::error!("cannot start the activity thread: {error}");
        }
        sender
    });
    // why: a failed send means the thread could not start, which was logged
    writer.send(message).ok();
}

/// Runs on any thread: adds an entry and has it written. A file that cannot be written is logged
/// and shown on the page; the entry stays until the app quits.
pub fn record(entry: Entry) {
    send(Message::Record(entry));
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
    // why: a Qt invokable has to take self, and the writer thread answers with the empty log
    #[expect(
        clippy::unused_self,
        reason = "a Qt invokable has to take self, and the writer thread answers with the empty log"
    )]
    fn clear(&self) {
        send(Message::Clear);
    }

    /// Shows what the writer thread read.
    fn show(mut self: Pin<&mut Self>, snapshot: &Snapshot) {
        let mut rust = self.as_mut().rust_mut();
        rust.entries = QString::from(snapshot.entries.as_str());
        rust.count = snapshot.count;
        rust.problem = QString::from(snapshot.problem.as_str());
        rust.problem_detail = QString::from(snapshot.problem_detail.as_str());
        rust.path = QString::from(snapshot.path.as_str());
        self.as_mut().entries_changed();
        self.as_mut().count_changed();
        self.as_mut().problem_changed();
        self.as_mut().problem_detail_changed();
        self.path_changed();
    }
}

impl cxx_qt::Initialize for ffi::ActivityLog {
    fn initialize(self: Pin<&mut Self>) {
        *LINK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(self.qt_thread());
        send(Message::Show);
    }
}
