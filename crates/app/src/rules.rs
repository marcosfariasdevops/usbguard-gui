//! The rules of the policy as a `QAbstractListModel`, next to [`crate::connection`]'s device list.
//!
//! The connection thread owns the one daemon handle, so this object has none: it sends
//! `Command::Refresh` and `Command::Remove` down the connection's channel and receives `Update::Rules`
//! and `Update::Removed` from it, queued onto the GUI thread. The two objects meet in [`LINK`], which
//! each fills in when it is created; the app has one of each. Like the device list this file only
//! converts and forwards: the rows, the changes between two listings and what Delete does are in
//! `usbguard_gui_core::rules_view`.

// why: clippy flags the boxed Rust struct in the code cxx-qt generates for the QObject, which is not ours to change
#![expect(
    clippy::unnecessary_box_returns,
    reason = "cxx-qt generates the boxed Rust struct of the QObject"
)]

use crate::text as words;
use core::pin::Pin;
use std::sync::Mutex;
use usbguard_gui_core::text::Message;

use cxx_qt::{CxxQtThread, CxxQtType, Threading};
use cxx_qt_lib::{
    QByteArray, QHash, QHashPair_i32_QByteArray, QList, QModelIndex, QString, QVariant,
};
use futures_channel::mpsc::UnboundedSender;
use usbguard_gui_core::connection::Command;
use usbguard_gui_core::daemon::{Error, RuleId, RuleLine};
use usbguard_gui_core::devices::{Change, UsbIds};
use usbguard_gui_core::rules_view::{Removal, RemoveOutcome, Row, diff, error_key, rows};

/// `Qt::UserRole`, where a model's own roles start.
const USER_ROLE: i32 = 0x0100;

/// The role names the QML delegates read, in role order.
const ROLES: [&str; 17] = [
    "ruleId",
    "ruleText",
    "target",
    "deviceName",
    "vendor",
    "product",
    "deviceId",
    "reach",
    "port",
    "kindsText",
    "conditional",
    "comment",
    "reason",
    "label",
    "readable",
    "targetText",
    "reachText",
];

/// What the connection thread reaches the GUI thread's model through, and the model the connection
/// through.
struct Link {
    commands: Option<UnboundedSender<Command>>,
    model: Option<CxxQtThread<ffi::RulesModel>>,
}

static LINK: Mutex<Link> = Mutex::new(Link {
    commands: None,
    model: None,
});

fn link() -> std::sync::MutexGuard<'static, Link> {
    // why: nothing panics while holding the lock, so it is never poisoned; if it were, the data is still plain
    LINK.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The connection tells this file how to ask it for things. Called once, before its thread starts.
pub fn connect(commands: UnboundedSender<Command>) {
    link().commands = Some(commands);
}

/// Runs on the connection thread: a listing arrived or failed.
pub fn listed(result: &Result<Vec<RuleLine>, Error>, ids: &UsbIds) {
    let Some(model) = link().model.clone() else {
        return;
    };
    let result = result
        .as_ref()
        .map(|lines| rows(lines, ids))
        .map_err(Clone::clone);
    // why: a failed queue means the model is gone, and nobody is left to tell
    model.queue(move |object| object.apply(result)).ok();
}

/// Runs on the connection thread: a delete ended.
pub fn removed(removal: Removal, outcome: RemoveOutcome) {
    if let Some(model) = link().model.clone() {
        // why: as above
        model
            .queue(move |object| object.finish(&removal, &outcome))
            .ok();
    }
}

/// Runs on the connection thread: the daemon is not reachable, so the rules are not known.
pub fn cleared() {
    if let Some(model) = link().model.clone() {
        // why: as above
        model.queue(ffi::RulesModel::clear).ok();
    }
}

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
        /// The rules of the policy in the daemon's order. `loaded`: a listing has arrived since the
        /// daemon was reached. `problem` is empty, or `denied`, `notRunning` or `error` when the last
        /// listing failed, in words in `problem_text`. `busy` is true while a delete
        /// waits for its password prompt.
        #[qobject]
        #[qml_element]
        #[base = QAbstractListModel]
        #[qproperty(bool, loaded)]
        #[qproperty(QString, problem)]
        #[qproperty(QString, problem_text)]
        #[qproperty(i32, rule_count)]
        #[qproperty(bool, busy)]
        type RulesModel = super::RulesModelRust;

        #[cxx_override]
        fn data(self: &RulesModel, index: &QModelIndex, role: i32) -> QVariant;

        #[cxx_override]
        fn row_count(self: &RulesModel, parent: &QModelIndex) -> i32;

        #[cxx_override]
        fn role_names(self: &RulesModel) -> QHash_i32_QByteArray;

        #[inherit]
        fn index(self: &RulesModel, row: i32, column: i32, parent: &QModelIndex) -> QModelIndex;

        #[inherit]
        unsafe fn begin_insert_rows(
            self: Pin<&mut RulesModel>,
            parent: &QModelIndex,
            first: i32,
            last: i32,
        );

        #[inherit]
        unsafe fn end_insert_rows(self: Pin<&mut RulesModel>);

        #[inherit]
        unsafe fn begin_remove_rows(
            self: Pin<&mut RulesModel>,
            parent: &QModelIndex,
            first: i32,
            last: i32,
        );

        #[inherit]
        unsafe fn end_remove_rows(self: Pin<&mut RulesModel>);

        #[inherit]
        unsafe fn begin_reset_model(self: Pin<&mut RulesModel>);

        #[inherit]
        unsafe fn end_reset_model(self: Pin<&mut RulesModel>);

        #[inherit]
        #[qsignal]
        fn data_changed(
            self: Pin<&mut RulesModel>,
            top_left: &QModelIndex,
            bottom_right: &QModelIndex,
            roles: &QList_i32,
        );

        /// A delete ended. `result` is `done`, `denied`, `notRunning`, `error`, `changed` (the rule
        /// is no longer what the list showed; nothing was removed), `busy`, or `confirmCertain` and
        /// `confirmPossible` when removing it would lock the user out (nothing was changed; `names`
        /// are the input devices that would stop working, one per line). `text` says in words what
        /// happened, for the outcomes that have a sentence; empty for the others.
        #[qsignal]
        fn removal_finished(
            self: Pin<&mut RulesModel>,
            rule_id: i32,
            result: &QString,
            detail: &QString,
            names: &QString,
            text: &QString,
        );

        /// List the rules again now. They are also listed after every change the app makes.
        #[qinvokable]
        fn refresh(self: &RulesModel);

        /// Delete the rule with this id. `confirmed`: the user has seen the lock-out warning.
        #[qinvokable]
        fn remove_rule(self: Pin<&mut RulesModel>, rule_id: i32, confirmed: bool);
    }

    impl cxx_qt::Threading for RulesModel {}
    impl cxx_qt::Initialize for RulesModel {}
}

#[derive(Default)]
pub struct RulesModelRust {
    loaded: bool,
    problem: QString,
    problem_text: QString,
    rule_count: i32,
    busy: bool,
    /// How the rule being deleted is named in a sentence.
    removing: String,
    rows: Vec<Row>,
    next_ticket: u64,
}

fn text(value: &str) -> QVariant {
    QVariant::from(&QString::from(value))
}

fn index_of(at: usize) -> i32 {
    i32::try_from(at).unwrap_or(i32::MAX)
}

impl ffi::RulesModel {
    fn data(&self, index: &QModelIndex, role: i32) -> QVariant {
        let Some(row) = usize::try_from(index.row())
            .ok()
            .and_then(|at| self.rust().rows.get(at))
        else {
            return QVariant::default();
        };
        match role - USER_ROLE {
            0 => QVariant::from(&i32::try_from(row.id.0).unwrap_or(i32::MAX)),
            1 => text(&row.text),
            2 => text(row.target_key()),
            3 => text(&row.name),
            4 => text(&row.vendor),
            5 => text(&row.product),
            6 => text(&row.device_id),
            7 => text(row.reach.key()),
            8 => text(&row.port),
            9 => text(&words::list(
                &row.kinds
                    .iter()
                    .copied()
                    .map(Message::DeviceKind)
                    .collect::<Vec<_>>(),
            )),
            10 => QVariant::from(&row.conditional),
            11 => text(&row.comment),
            12 => text(&row.problem),
            13 => text(row.label()),
            14 => QVariant::from(&row.readable()),
            15 => text(&words::show(&Message::rule_target(row.target))),
            16 => text(&Message::reach_text(row.reach)),
            _ => QVariant::default(),
        }
    }

    fn row_count(&self, _parent: &QModelIndex) -> i32 {
        index_of(self.rust().rows.len())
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

    // why: a Qt invokable has to take self; the channel it sends on is shared by every model
    #[expect(
        clippy::unused_self,
        reason = "a Qt invokable has to take self; the channel it sends on is shared by every model"
    )]
    fn refresh(&self) {
        // why: a send fails only when the thread has ended, and then there is nothing to ask
        if let Some(commands) = &link().commands {
            commands.unbounded_send(Command::Refresh).ok();
        }
    }

    fn remove_rule(mut self: Pin<&mut Self>, rule_id: i32, confirmed: bool) {
        let Ok(id) = u32::try_from(rule_id) else {
            return;
        };
        if *self.busy() {
            return;
        }
        let Some((raw, label)) = self
            .rust()
            .rows
            .iter()
            .find(|row| row.id.0 == id)
            .map(|row| (row.raw.clone(), row.label().to_owned()))
        else {
            return;
        };
        self.as_mut().rust_mut().removing = label;
        let ticket = self.rust().next_ticket + 1;
        self.as_mut().rust_mut().next_ticket = ticket;
        let removal = Removal {
            ticket,
            id: RuleId(id),
            text: raw,
            confirmed,
        };
        let sent = link()
            .commands
            .as_ref()
            .is_some_and(|commands| commands.unbounded_send(Command::Remove(removal)).is_ok());
        if sent {
            self.set_busy(true);
        }
    }

    /// Runs on the GUI thread, queued by the connection thread.
    fn apply(mut self: Pin<&mut Self>, result: Result<Vec<Row>, Error>) {
        match result {
            Ok(new) => {
                // Counts only: a rule can hold a device serial, which is never logged.
                log::info!("{} rules listed", new.len());
                self.as_mut().set_problem(QString::default());
                self.as_mut().set_problem_text(QString::default());
                self.as_mut().replace(new);
                self.set_loaded(true);
            }
            Err(error) => {
                log::warn!("listing the rules failed: {error}");
                self.as_mut().set_problem(QString::from(error_key(&error)));
                self.set_problem_text(QString::from(
                    words::show(&Message::rules_not_listed_because(&error)).as_str(),
                ));
            }
        }
    }

    /// Runs on the GUI thread: the daemon is not reachable.
    fn clear(mut self: Pin<&mut Self>) {
        self.as_mut().set_loaded(false);
        self.as_mut().set_problem(QString::default());
        self.as_mut().set_problem_text(QString::default());
        self.replace(Vec::new());
    }

    /// Plays the changes from the rows now to `new` into the model, so a view keeps its place.
    fn replace(mut self: Pin<&mut Self>, new: Vec<Row>) {
        if let Some(changes) = diff(&self.rust().rows, &new) {
            self.as_mut().play(changes, &new);
        } else {
            // SAFETY: see `begin_remove_rows` in `play`: the same bracket, around the replacement of every row.
            unsafe { self.as_mut().begin_reset_model() };
            self.as_mut().rust_mut().rows = new;
            // SAFETY: closes the `begin_reset_model` above.
            unsafe { self.as_mut().end_reset_model() };
        }
        let count = index_of(self.rust().rows.len());
        self.set_rule_count(count);
    }

    /// Plays `changes`, which turn the rows now into `new`, one bracketed edit at a time.
    fn play(mut self: Pin<&mut Self>, changes: Vec<Change>, new: &[Row]) {
        let no_parent = QModelIndex::default();
        for change in changes {
            match change {
                Change::Remove(at) => {
                    let row = index_of(at);
                    // SAFETY: called on this model's own QObject from the Qt thread that runs the callback, and
                    // closed by `end_remove_rows` after the one edit of the rows, with no other model call between.
                    unsafe { self.as_mut().begin_remove_rows(&no_parent, row, row) };
                    self.as_mut().rust_mut().rows.remove(at);
                    // SAFETY: closes the `begin_remove_rows` above, on the same QObject and thread.
                    unsafe { self.as_mut().end_remove_rows() };
                }
                Change::Insert(at) => {
                    let row = index_of(at);
                    // SAFETY: as for `begin_remove_rows`: the same QObject and thread, closed by `end_insert_rows`
                    // after the one edit of the rows.
                    unsafe { self.as_mut().begin_insert_rows(&no_parent, row, row) };
                    self.as_mut().rust_mut().rows.insert(at, new[at].clone());
                    // SAFETY: closes the `begin_insert_rows` above, on the same QObject and thread.
                    unsafe { self.as_mut().end_insert_rows() };
                }
                Change::Update(at) => {
                    self.as_mut().rust_mut().rows[at] = new[at].clone();
                    let index = self.index(index_of(at), 0, &no_parent);
                    self.as_mut()
                        .data_changed(&index, &index, &QList::<i32>::default());
                }
            }
        }
    }

    fn finish(mut self: Pin<&mut Self>, removal: &Removal, outcome: &RemoveOutcome) {
        log::info!("rule removal: {}", outcome.key());
        self.as_mut().set_busy(false);
        let names = match outcome {
            RemoveOutcome::NeedsConfirmation { names, .. } => names.join("\n"),
            _ => String::new(),
        };
        let rule = if self.rust().removing.is_empty() {
            words::show(&Message::RuleWithoutName)
        } else {
            self.rust().removing.clone()
        };
        let text = Message::removal_outcome(&rule, outcome)
            .map_or_else(String::new, |message| words::show(&message));
        self.removal_finished(
            i32::try_from(removal.id.0).unwrap_or(i32::MAX),
            &QString::from(outcome.key()),
            &QString::from(outcome.detail().as_str()),
            &QString::from(names.as_str()),
            &QString::from(text.as_str()),
        );
    }
}

impl cxx_qt::Initialize for ffi::RulesModel {
    fn initialize(self: Pin<&mut Self>) {
        link().model = Some(self.qt_thread());
        // the listing made on connecting went to nobody if this object is newer than the connection
        self.refresh();
    }
}
