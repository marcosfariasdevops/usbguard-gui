//! The first-run assistant as a `QObject` that is also the list of devices to choose from (a
//! `QAbstractListModel`). Everything it knows comes from `usbguard_gui_core::first_run`; this file
//! converts and forwards, one short thread per job, each answer queued onto the GUI thread. A job
//! opens its own connection to the daemon, and only when the bus says the daemon runs (ADR 0004), so
//! it never waits on, or disturbs, the connection loop of `connection.rs`.
//!
//! The commands the pages show are only text ([`command`](ffi::PolicySetup::command)); nothing here
//! runs one. A change goes through the helper, one password prompt, whenever it is installed, and
//! otherwise to the daemon, one prompt per write (ADR 0015); `prompts` says which before it starts.

use crate::text as words;
use core::future::Future;
use core::pin::Pin;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::thread;
use usbguard_gui_core::text::Message;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{
    QByteArray, QHash, QHashPair_i32_QByteArray, QList, QModelIndex, QString, QVariant,
};
use usbguard_gui_core::apply::{Resolution, Store};
use usbguard_gui_core::connection::Connector;
use usbguard_gui_core::daemon::{DeviceHandle, Error, SystemBus};
use usbguard_gui_core::devices::UsbIds;
use usbguard_gui_core::first_run::{self, Candidate, Failure, Interrupted, Review, commands};

/// `Qt::UserRole`, where a model's own roles start.
const USER_ROLE: i32 = 0x0100;

/// The role names the QML delegates read, in role order.
const ROLES: [&str; 13] = [
    "handle", "label", "vendor", "product", "deviceId", "kindName", "kindIcon", "port", "external",
    "storage", "always", "chosen", "rule",
];

#[cxx_qt::bridge]
mod ffi {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qmodelindex.h");
        type QModelIndex = cxx_qt_lib::QModelIndex;
        include!("cxx-qt-lib/qvariant.h");
        type QVariant = cxx_qt_lib::QVariant;
        include!("cxx-qt-lib/qhash.h");
        type QHash_i32_QByteArray = cxx_qt_lib::QHash<cxx_qt_lib::QHashPair_i32_QByteArray>;
        include!("cxx-qt-lib/qlist.h");
        type QList_i32 = cxx_qt_lib::QList<i32>;
        include!(<QtCore/QAbstractListModel>);
        type QAbstractListModel;
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        /// The first-run assistant. The list is the connected devices to choose from while the policy is
        /// empty. `busy` is true while a job runs. `rules`, `ruleCount`, `prompts` and `lockout` describe
        /// the choice now: the rules that would be written (one per line), how many password prompts
        /// writing them costs, and the input devices that would stop working (one per line, empty when
        /// none). `pending` is empty, or what is live after an interrupted change: `old`, `target` or
        /// `mixed`, with its counts and the cost of each way out.
        #[qobject]
        #[qml_element]
        #[base = QAbstractListModel]
        #[qproperty(bool, busy)]
        #[qproperty(QString, rules)]
        #[qproperty(i32, rule_count)]
        #[qproperty(i32, prompts)]
        #[qproperty(QString, lockout)]
        #[qproperty(QString, pending)]
        #[qproperty(i32, pending_old)]
        #[qproperty(i32, pending_target)]
        #[qproperty(i32, restore_prompts)]
        #[qproperty(i32, finish_prompts)]
        #[qproperty(QString, restore_lockout)]
        #[qproperty(QString, finish_lockout)]
        type PolicySetup = super::PolicySetupRust;

        #[cxx_override]
        fn data(self: &PolicySetup, index: &QModelIndex, role: i32) -> QVariant;

        #[cxx_override]
        fn row_count(self: &PolicySetup, parent: &QModelIndex) -> i32;

        #[cxx_override]
        fn role_names(self: &PolicySetup) -> QHash_i32_QByteArray;

        #[inherit]
        fn index(self: &PolicySetup, row: i32, column: i32, parent: &QModelIndex) -> QModelIndex;

        #[inherit]
        unsafe fn begin_reset_model(self: Pin<&mut PolicySetup>);

        #[inherit]
        unsafe fn end_reset_model(self: Pin<&mut PolicySetup>);

        #[inherit]
        #[qsignal]
        fn data_changed(
            self: Pin<&mut PolicySetup>,
            top_left: &QModelIndex,
            bottom_right: &QModelIndex,
            roles: &QList_i32,
        );

        /// The devices were listed. `result` is `ok`, or `notEmpty` (the daemon has rules now),
        /// `denied`, `notRunning` or `error`; `text` says in words what went wrong, empty when nothing did.
        #[qsignal]
        fn load_done(self: Pin<&mut PolicySetup>, result: &QString, text: &QString);

        /// The rules for the choice were reviewed; `result` and `text` as for `loadDone`.
        #[qsignal]
        fn review_done(self: Pin<&mut PolicySetup>, result: &QString, text: &QString);

        /// Generating ended. `result` is `done`, `lockout` (nothing was written), `nothingChosen`,
        /// `notEmpty`, `pending`, `journal`, `denied`, `notRunning` or `error`. `text` says in
        /// words what the page tells the user, empty when it tells nothing. `unfinished`: some writes went
        /// through and a journal is kept. `prompts`: the password prompts it took.
        #[qsignal]
        fn generate_done(
            self: Pin<&mut PolicySetup>,
            result: &QString,
            text: &QString,
            unfinished: bool,
            prompts: i32,
        );

        /// Looking for an interrupted change ended: `result` is `ok` (see `pending`), `journal`,
        /// `denied`, `notRunning` or `error`. `text` says in words why the record of an unfinished
        /// change cannot be read, for `journal`; else empty.
        #[qsignal]
        fn pending_checked(self: Pin<&mut PolicySetup>, result: &QString, text: &QString);

        /// Settling an interrupted change ended; `result` is as for `generateDone`, `names` are the
        /// devices that would stop working for `lockout`, one per line, and `text` says in words what the
        /// page tells the user, empty when it tells nothing.
        #[qsignal]
        fn settle_done(
            self: Pin<&mut PolicySetup>,
            result: &QString,
            text: &QString,
            names: &QString,
        );

        /// List the connected devices to choose from. Only while the daemon runs and has no rules.
        #[qinvokable]
        fn load(self: Pin<&mut PolicySetup>);

        /// Tick or untick a device. A root hub cannot be unticked.
        #[qinvokable]
        fn set_checked(self: Pin<&mut PolicySetup>, row: i32, checked: bool);

        /// Write the rules for the ticked devices and allow them now. `label` names the change in
        /// the helper's password prompt.
        #[qinvokable]
        fn generate(self: Pin<&mut PolicySetup>, label: &QString);

        /// Look for a journal an interrupted change left.
        #[qinvokable]
        fn check_pending(self: Pin<&mut PolicySetup>);

        /// Settle the journal: `restore` the old rules or finish the change. `confirmed`: the user saw
        /// the lock-out. `label` names the change in the helper's password prompt.
        #[qinvokable]
        fn settle(self: Pin<&mut PolicySetup>, restore: bool, confirmed: bool, label: &QString);

        /// A command to copy, by name: `setup`, `diagnose`, `version`, `allowReads`, or
        /// `install-fedora`, `install-debian`, `install-arch`. Empty for another name.
        #[qinvokable]
        fn command(self: &PolicySetup, key: &QString) -> QString;
    }

    impl cxx_qt::Threading for PolicySetup {}
}

struct Entry {
    candidate: Candidate,
    checked: bool,
}

/// Reviews run one at a time, so ticking fast cannot start many.
#[derive(Default, PartialEq, Eq)]
enum ReviewState {
    #[default]
    Idle,
    Running,
    /// The choice changed while one ran: another follows, for the latest choice.
    Again,
}

#[derive(Default)]
pub struct PolicySetupRust {
    busy: bool,
    rules: QString,
    rule_count: i32,
    prompts: i32,
    lockout: QString,
    pending: QString,
    pending_old: i32,
    pending_target: i32,
    restore_prompts: i32,
    finish_prompts: i32,
    restore_lockout: QString,
    finish_lockout: QString,
    entries: Vec<Entry>,
    review: ReviewState,
    /// A look for a journal was asked for while a job ran.
    check_wanted: bool,
}

fn text(value: &str) -> QVariant {
    QVariant::from(&QString::from(value))
}

/// A message in words, or nothing for no message.
fn said(message: Option<Message>) -> String {
    message.map_or_else(String::new, |message| words::show(&message))
}

fn count(value: usize) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

fn lines(names: &[String]) -> QString {
    QString::from(names.join("\n").as_str())
}

/// Runs `job` on its own thread; `false` when the thread could not start.
fn spawn(name: &str, job: impl FnOnce() + Send + 'static) -> bool {
    match thread::Builder::new().name(name.to_owned()).spawn(job) {
        Ok(_) => true,
        Err(error) => {
            log::error!("cannot start the {name} thread: {error}");
            false
        }
    }
}

/// Runs a job's future to its end. A panic in it (`unfinished`: a write job, which may have left a
/// journal) becomes a failure, so the answer is still queued and
/// `busy` is cleared.
fn run<R>(unfinished: bool, job: impl Future<Output = Result<R, Failure>>) -> Result<R, Failure> {
    catch_unwind(AssertUnwindSafe(|| futures_executor::block_on(job))).unwrap_or_else(|_| {
        log::error!("a first-run job panicked");
        Err(Failure::Daemon {
            error: Error::Other("the job stopped unexpectedly".to_owned()),
            unfinished,
        })
    })
}

fn store() -> Result<Store, Failure> {
    Store::in_state_home(std::env::var_os("XDG_STATE_HOME"), std::env::var_os("HOME")).ok_or_else(
        || Failure::Journal("no state directory: XDG_STATE_HOME and HOME are unset".to_owned()),
    )
}

impl ffi::PolicySetup {
    fn data(&self, index: &QModelIndex, role: i32) -> QVariant {
        let Some(entry) = usize::try_from(index.row())
            .ok()
            .and_then(|at| self.rust().entries.get(at))
        else {
            return QVariant::default();
        };
        let c = &entry.candidate;
        match role - USER_ROLE {
            0 => QVariant::from(&i32::try_from(c.row.handle.0).unwrap_or(i32::MAX)),
            1 => text(c.row.label()),
            2 => text(&c.row.vendor),
            3 => text(&c.row.product),
            4 => text(&c.row.id),
            5 => text(&words::show(&Message::DeviceKind(c.row.kinds[0]))),
            6 => text(c.row.kinds[0].icon()),
            7 => text(&c.row.port),
            8 => QVariant::from(&c.external),
            9 => QVariant::from(&c.storage),
            10 => QVariant::from(&c.required),
            11 => QVariant::from(&entry.checked),
            12 => text(&c.rule),
            _ => QVariant::default(),
        }
    }

    fn row_count(&self, _parent: &QModelIndex) -> i32 {
        count(self.rust().entries.len())
    }

    // why: a Qt override has to take self, the roles are the same for every model
    #[expect(
        clippy::unused_self,
        reason = "a Qt override has to take self, the roles are the same for every model"
    )]
    fn role_names(&self) -> QHash<QHashPair_i32_QByteArray> {
        let mut names = QHash::<QHashPair_i32_QByteArray>::default();
        for (at, name) in (USER_ROLE..).zip(ROLES) {
            names.insert(at, QByteArray::from(name));
        }
        names
    }

    // why: the command texts are fixed strings of core, the key only picks one
    #[expect(
        clippy::unused_self,
        reason = "the command texts are fixed strings of core, the key only picks one"
    )]
    fn command(&self, key: &QString) -> QString {
        QString::from(commands::by_key(&key.to_string()).unwrap_or_default())
    }

    fn load(mut self: Pin<&mut Self>) {
        if *self.busy() {
            return;
        }
        self.as_mut().set_busy(true);
        let gui = self.qt_thread();
        let started = spawn("usbguard-setup-load", move || {
            let result = run(false, async {
                let ids = UsbIds::shared();
                let bus = SystemBus::new();
                let daemon = first_run::open(&bus).await?;
                first_run::load(&daemon, ids).await
            });
            gui.queue(move |object| object.got_candidates(result)).ok();
        });
        if !started {
            self.set_busy(false);
        }
    }

    fn got_candidates(mut self: Pin<&mut Self>, result: Result<Vec<Candidate>, Failure>) {
        self.as_mut().finish_job();
        // SAFETY: called on this model's own QObject from the Qt thread that runs the callback; the rows are edited only after it and `end_reset_model` follows before any other call on the model, so Qt sees a reset as one bracketed change.
        unsafe { self.as_mut().begin_reset_model() };
        let ok = result.is_ok();
        let (key, text) = match result {
            Ok(found) => {
                log::info!("first run: {} devices to choose from", found.len());
                self.as_mut().rust_mut().entries = found
                    .into_iter()
                    .map(|candidate| Entry {
                        checked: candidate.checked_by_default(),
                        candidate,
                    })
                    .collect();
                ("ok", String::new())
            }
            Err(failure) => {
                log::warn!("first run: listing failed: {}", failure.key());
                self.as_mut().rust_mut().entries.clear();
                (
                    failure.key(),
                    said(Message::devices_not_listed_because(&failure)),
                )
            }
        };
        // SAFETY: closes the `begin_reset_model` above on the same QObject and thread, after the one edit of the rows.
        unsafe { self.as_mut().end_reset_model() };
        self.as_mut()
            .load_done(&QString::from(key), &QString::from(text.as_str()));
        if ok {
            self.review();
        }
    }

    fn set_checked(mut self: Pin<&mut Self>, row: i32, checked: bool) {
        let Ok(at) = usize::try_from(row) else {
            return;
        };
        let Some(entry) = self.rust().entries.get(at) else {
            return;
        };
        if entry.candidate.required || entry.checked == checked {
            return;
        }
        self.as_mut().rust_mut().entries[at].checked = checked;
        let index = self.index(row, 0, &QModelIndex::default());
        self.as_mut()
            .data_changed(&index, &index, &QList::<i32>::default());
        self.review();
    }

    /// A job ended: idle again, and run the look for a journal that was asked for meanwhile.
    fn finish_job(mut self: Pin<&mut Self>) {
        self.as_mut().set_busy(false);
        if self.rust().check_wanted {
            self.as_mut().rust_mut().check_wanted = false;
            self.check_pending();
        }
    }

    fn checked_handles(&self) -> Vec<DeviceHandle> {
        self.rust()
            .entries
            .iter()
            .filter(|e| e.checked)
            .map(|e| e.candidate.row.handle)
            .collect()
    }

    /// Reads what the choice now would write; a newer ask makes an older answer void.
    fn review(mut self: Pin<&mut Self>) {
        if self.rust().review != ReviewState::Idle {
            self.as_mut().rust_mut().review = ReviewState::Again;
            return;
        }
        self.as_mut().rust_mut().review = ReviewState::Running;
        let checked = self.checked_handles();
        let gui = self.qt_thread();
        let started = spawn("usbguard-setup-review", move || {
            let result = run(false, async {
                let ids = UsbIds::shared();
                let bus = SystemBus::new();
                let daemon = first_run::open(&bus).await?;
                let helper = bus.helper().await.is_some();
                first_run::review(&daemon, ids, bus.other_inputs(), helper, &checked).await
            });
            gui.queue(move |object| object.got_review(result)).ok();
        });
        if !started {
            self.as_mut().rust_mut().review = ReviewState::Idle;
        }
    }

    fn got_review(mut self: Pin<&mut Self>, result: Result<Review, Failure>) {
        let again = self.rust().review == ReviewState::Again;
        self.as_mut().rust_mut().review = ReviewState::Idle;
        if again {
            // the choice moved on while this ran: only the review of the latest one is shown
            self.review();
            return;
        }
        let (key, text) = match result {
            Ok(review) => {
                self.as_mut()
                    .set_rules(QString::from(review.rules.join("\n").as_str()));
                self.as_mut().set_rule_count(count(review.rules.len()));
                self.as_mut().set_prompts(count(review.prompts));
                self.as_mut()
                    .set_lockout(lines(&review.lockout.unwrap_or_default()));
                ("ok", String::new())
            }
            Err(failure) => {
                log::warn!("first run: review failed: {}", failure.key());
                self.as_mut().set_rules(QString::default());
                self.as_mut().set_rule_count(0);
                self.as_mut().set_prompts(0);
                self.as_mut().set_lockout(QString::default());
                (
                    failure.key(),
                    said(Message::devices_not_listed_because(&failure)),
                )
            }
        };
        self.review_done(&QString::from(key), &QString::from(text.as_str()));
    }

    fn generate(mut self: Pin<&mut Self>, label: &QString) {
        if *self.busy() {
            return;
        }
        self.as_mut().set_busy(true);
        let checked = self.checked_handles();
        let label = label.to_string();
        let gui = self.qt_thread();
        let started = spawn("usbguard-setup-generate", move || {
            let result = run(true, async {
                let ids = UsbIds::shared();
                let store = store()?;
                let bus = SystemBus::new();
                let daemon = first_run::open(&bus).await?;
                let helper = bus.helper().await;
                first_run::generate(
                    &daemon,
                    &store,
                    ids,
                    bus.other_inputs(),
                    (helper.as_ref(), &label),
                    &checked,
                )
                .await
            });
            gui.queue(move |object| object.got_generated(result)).ok();
        });
        if !started {
            self.set_busy(false);
        }
    }

    fn got_generated(
        mut self: Pin<&mut Self>,
        result: Result<usbguard_gui_core::apply::Outcome, Failure>,
    ) {
        self.as_mut().finish_job();
        let (key, text, unfinished, prompts) = match result {
            Ok(outcome) => {
                log::info!(
                    "first run: wrote {} rules, {} devices allowed",
                    outcome.appended,
                    outcome.devices_updated
                );
                ("done", String::new(), false, outcome.prompts)
            }
            Err(failure) => {
                log::warn!("first run: generating failed: {}", failure.key());
                (
                    failure.key(),
                    said(Message::write_failed_because(&failure)),
                    failure.unfinished(),
                    0,
                )
            }
        };
        self.generate_done(
            &QString::from(key),
            &QString::from(text.as_str()),
            unfinished,
            count(prompts),
        );
    }

    fn check_pending(mut self: Pin<&mut Self>) {
        if *self.busy() {
            // after the job that is running, so it never reads a journal half way through a change
            self.as_mut().rust_mut().check_wanted = true;
            return;
        }
        self.as_mut().set_busy(true);
        let gui = self.qt_thread();
        let started = spawn("usbguard-setup-pending", move || {
            let result = run(false, async {
                let ids = UsbIds::shared();
                let store = store()?;
                let bus = SystemBus::new();
                let daemon = first_run::open(&bus).await?;
                let helper = bus.helper().await.is_some();
                first_run::interrupted(&daemon, &store, ids, bus.other_inputs(), helper).await
            });
            gui.queue(move |object| object.got_pending(result)).ok();
        });
        if !started {
            self.set_busy(false);
        }
    }

    fn got_pending(mut self: Pin<&mut Self>, result: Result<Option<Interrupted>, Failure>) {
        self.as_mut().finish_job();
        let (key, text) = match result {
            Ok(left) => {
                self.as_mut().show_pending(left.as_ref());
                ("ok", String::new())
            }
            Err(failure) => {
                log::warn!("first run: looking for a journal failed: {}", failure.key());
                self.as_mut().show_pending(None);
                (
                    failure.key(),
                    said(Message::journal_unreadable_because(&failure)),
                )
            }
        };
        self.pending_checked(&QString::from(key), &QString::from(text.as_str()));
    }

    fn show_pending(mut self: Pin<&mut Self>, left: Option<&Interrupted>) {
        let Some(left) = left else {
            self.as_mut().set_pending(QString::default());
            return;
        };
        log::info!("an interrupted rule change was found: {}", left.live_key());
        let none = Vec::new();
        self.as_mut().set_pending_old(count(left.old));
        self.as_mut().set_pending_target(count(left.target));
        self.as_mut()
            .set_restore_prompts(count(left.restore.prompts));
        self.as_mut().set_finish_prompts(count(left.finish.prompts));
        self.as_mut()
            .set_restore_lockout(lines(left.restore.lockout.as_ref().unwrap_or(&none)));
        self.as_mut()
            .set_finish_lockout(lines(left.finish.lockout.as_ref().unwrap_or(&none)));
        self.set_pending(QString::from(left.live_key()));
    }

    fn settle(mut self: Pin<&mut Self>, restore: bool, confirmed: bool, label: &QString) {
        if *self.busy() {
            return;
        }
        self.as_mut().set_busy(true);
        let label = label.to_string();
        let resolution = if restore {
            Resolution::RestoreOld
        } else {
            Resolution::FinishTarget
        };
        let gui = self.qt_thread();
        let started = spawn("usbguard-setup-settle", move || {
            let result = run(true, async {
                let ids = UsbIds::shared();
                let store = store()?;
                let bus = SystemBus::new();
                let daemon = first_run::open(&bus).await?;
                let helper = bus.helper().await;
                first_run::settle(
                    &daemon,
                    &store,
                    ids,
                    bus.other_inputs(),
                    (helper.as_ref(), &label),
                    resolution,
                    confirmed,
                )
                .await
            });
            gui.queue(move |object| object.got_settled(result)).ok();
        });
        if !started {
            self.set_busy(false);
        }
    }

    fn got_settled(
        mut self: Pin<&mut Self>,
        result: Result<usbguard_gui_core::apply::Outcome, Failure>,
    ) {
        self.as_mut().finish_job();
        let (key, text, names) = match result {
            Ok(_) => {
                log::info!("the interrupted rule change was settled");
                ("done", String::new(), String::new())
            }
            Err(failure) => {
                log::warn!("settling failed: {}", failure.key());
                let names = match &failure {
                    Failure::Lockout(names) => names.join("\n"),
                    _ => String::new(),
                };
                (
                    failure.key(),
                    said(Message::settle_failed_because(&failure)),
                    names,
                )
            }
        };
        self.settle_done(
            &QString::from(key),
            &QString::from(text.as_str()),
            &QString::from(names.as_str()),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The `required property` names of the delegate in `GeneratePolicyPage.qml`.
    fn delegate_requirements() -> Vec<&'static str> {
        const PAGE: &str = include_str!("../qml/GeneratePolicyPage.qml");
        let (_, delegate) = PAGE
            .split_once("delegate: QQC2.ItemDelegate {")
            .expect("the page has a delegate");
        delegate
            .lines()
            .take_while(|line| *line != "        }")
            .filter_map(|line| line.trim().strip_prefix("required property "))
            .filter_map(|rest| rest.split_whitespace().nth(1))
            .collect()
    }

    #[test]
    fn delegate_requires_only_roles_of_the_model() {
        let required = delegate_requirements();
        assert!(required.contains(&"always"), "the delegate was not found");
        for name in required {
            // `index` is the one required property a view supplies itself
            assert!(
                name == "index" || ROLES.contains(&name),
                "the delegate requires {name}, which no role of PolicySetup names"
            );
        }
    }

    #[test]
    fn a_panicking_job_becomes_a_failure() {
        let result: Result<(), Failure> = run(true, async { panic!("injected") });
        let failure = result.expect_err("the panic is an error");
        assert_eq!(failure.key(), "error");
        assert_eq!(failure.detail(), "the job stopped unexpectedly");
        assert!(
            failure.unfinished(),
            "a panic while writing leaves a journal to look for"
        );
    }
}
