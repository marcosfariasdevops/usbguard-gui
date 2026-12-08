//! The rules of the policy as a `QAbstractListModel`, next to [`crate::connection`]'s device list.
//!
//! The session (ADR 0024) lists the rules, deletes them and works out the changes between two
//! listings; this object asks it to and plays what it hands over into the model. Like the device
//! list this file only converts and forwards: the rows and what Delete does are in
//! `usbguard_gui_core::rules_view`.

// why: clippy flags the boxed Rust struct in the code cxx-qt generates for the QObject, which is not ours to change
#![expect(
    clippy::unnecessary_box_returns,
    reason = "cxx-qt generates the boxed Rust struct of the QObject"
)]

use crate::text as words;
use core::pin::Pin;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{
    QByteArray, QHash, QHashPair_i32_QByteArray, QList, QModelIndex, QString, QVariant,
};
use usbguard_gui_core::devices::Change;
use usbguard_gui_core::rules_view::{Removal, RemoveOutcome, Row, Status};
use usbguard_gui_core::text::{Message, RowText, RulePage};
use usbguard_gui_session::{Error, Event, RuleId, Rules, RulesOffer, Session};

use crate::keys;
use crate::session;
use crate::variant::changed_span;

/// `Qt::UserRole`, where a model's own roles start.
const USER_ROLE: i32 = 0x0100;

/// The role of a rule's accessible name, which holds its place in the list.
const ACCESSIBLE_ROLE: i32 = USER_ROLE + 10;

/// The role names the QML delegates read, in role order.
const ROLES: [&str; 11] = [
    "ruleId",
    "ruleText",
    "target",
    "title",
    "maker",
    "makerLine",
    "decision",
    "details",
    "sentenceName",
    "readable",
    "accessibleName",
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
        /// The rules of the policy in the daemon's order. `loaded`: a listing has arrived since the
        /// daemon was reached. `problem` is empty, or `denied`, `notRunning` or `error` when the last
        /// listing failed, in words in `problem_text`. `busy` is true while a delete
        /// waits for its password prompt, and `canDelete` says whether Delete takes a click now: both as the session
        /// says them (`RulesOffer`). Each row says what its rule does (`decision`) and its facts in one line
        /// (`details`, empty for none), and its accessible name with its place in the list (`accessibleName`), as core
        /// says them. `statusText` is what the page says in place of the list when there is
        /// none to show (not connected, loading, no rules), as core says, with `statusExplained` below it; both
        /// empty while the list shows.
        #[qobject]
        #[qml_element]
        #[base = QAbstractListModel]
        #[qproperty(bool, loaded)]
        #[qproperty(QString, problem)]
        #[qproperty(QString, problem_text)]
        #[qproperty(i32, rule_count)]
        #[qproperty(bool, busy)]
        #[qproperty(bool, can_delete)]
        #[qproperty(QString, status_text)]
        #[qproperty(QString, status_explained)]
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
        /// happened, for the outcomes that have a sentence; empty for the others. `tone` says how to show it, as the shared code names how grave it is: `information`, `positive`, `warning` or `error`.
        #[qsignal]
        fn removal_finished(
            self: Pin<&mut RulesModel>,
            rule_id: i32,
            result: &QString,
            tone: &QString,
            names: &QString,
            text: &QString,
        );

        /// List the rules again now. They are also listed after every change the app makes.
        #[qinvokable]
        fn refresh(self: &RulesModel);

        /// Delete the rule with this id. `confirmed`: the user has seen the lock-out warning.
        #[qinvokable]
        fn remove_rule(self: &RulesModel, rule_id: i32, confirmed: bool);
    }

    impl cxx_qt::Threading for RulesModel {}
    impl cxx_qt::Initialize for RulesModel {}
}

// why: each bool is a QML property the bridge declares, one field apiece
#[expect(
    clippy::struct_excessive_bools,
    reason = "each bool is a QML property the bridge declares, one field apiece"
)]
pub struct RulesModelRust {
    loaded: bool,
    problem: QString,
    problem_text: QString,
    rule_count: i32,
    busy: bool,
    can_delete: bool,
    status_text: QString,
    status_explained: QString,
    /// The daemon is reached.
    connected: bool,
    rows: Vec<Row>,
}

impl Default for RulesModelRust {
    /// Before the session's first word, nothing waits ([`RulesOffer::default`]).
    fn default() -> Self {
        let offer = RulesOffer::default();
        Self {
            loaded: false,
            problem: QString::default(),
            problem_text: QString::default(),
            rule_count: 0,
            busy: offer.waiting,
            can_delete: offer.delete,
            status_text: QString::default(),
            status_explained: QString::default(),
            connected: false,
            rows: Vec::new(),
        }
    }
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
            2 => text(keys::rule_target(row.target)),
            3 => text(&words::row(&RowText::rule_title(row, RulePage::Rules))),
            4 => text(&row.maker()),
            5 => text(&words::row(&RowText::rule_maker(row, RulePage::Rules))),
            6 => text(&words::row(&RowText::rule_decision(row))),
            7 => text(
                &Message::rule_details(row)
                    .map_or_else(String::new, |details| words::show(&details)),
            ),
            8 => text(&words::row(&RowText::rule_in_sentence(
                row.label(),
                RulePage::Rules,
            ))),
            9 => QVariant::from(&row.readable()),
            // the rule's place is part of its name: from 1, as the list counts
            10 => text(&words::show(&Message::rule_accessible(
                row,
                usize::try_from(index.row()).map_or(0, |at| at + 1),
            ))),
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

    // why: a Qt invokable has to take self; the session it asks is the frontend's one
    #[expect(
        clippy::unused_self,
        reason = "a Qt invokable has to take self; the session it asks is the frontend's one"
    )]
    fn refresh(&self) {
        session::with(Session::refresh_rules);
    }

    // why: a Qt invokable has to take self; the session it asks is the frontend's one
    #[expect(
        clippy::unused_self,
        reason = "a Qt invokable has to take self; the session it asks is the frontend's one"
    )]
    fn remove_rule(&self, rule_id: i32, confirmed: bool) {
        if let Ok(id) = u32::try_from(rule_id) {
            session::with(|session| session.remove_rule(RuleId(id), confirmed));
        }
    }

    /// Runs on the GUI thread: shows one event of the session's.
    fn hear(mut self: Pin<&mut Self>, event: Event) {
        self.as_mut().take_in(event);
        self.show_status();
    }

    /// What the page says in place of the list, as core says of the connection and the listing.
    fn show_status(mut self: Pin<&mut Self>) {
        let rust = self.rust();
        let status = Status::of(
            rust.connected,
            rust.loaded,
            !rust.problem.is_empty(),
            rust.rows.len(),
        );
        let said = |message: Option<Message>| {
            QString::from(message.as_ref().map_or_default(words::show).as_str())
        };
        self.as_mut()
            .set_status_text(said(status.map(Message::rules_status)));
        self.set_status_explained(said(status.and_then(Message::rules_status_explained)));
    }

    fn take_in(mut self: Pin<&mut Self>, event: Event) {
        match event {
            Event::Connection(state) => self.as_mut().rust_mut().connected = state.is_connected(),
            Event::Rules(Rules::Listed { rows, changes, .. }) => {
                self.as_mut().set_problem(QString::default());
                self.as_mut().set_problem_text(QString::default());
                self.as_mut().replace(rows, changes);
                self.set_loaded(true);
            }
            Event::Rules(Rules::Failed(error)) => self.failed(&error),
            Event::Rules(Rules::Cleared) => self.clear(),
            Event::RulesBusy(offer) => {
                self.as_mut().set_busy(offer.waiting);
                self.set_can_delete(offer.delete);
            }
            Event::RuleRemoved {
                removal,
                outcome,
                label,
            } => self.finish(&removal, &outcome, &label),
            _ => {}
        }
    }

    fn failed(mut self: Pin<&mut Self>, error: &Error) {
        self.as_mut()
            .set_problem(QString::from(keys::daemon_error(error)));
        self.set_problem_text(QString::from(
            words::show(&Message::rules_not_listed_because(error)).as_str(),
        ));
    }

    /// Runs on the GUI thread: the daemon is not reachable.
    fn clear(mut self: Pin<&mut Self>) {
        self.as_mut().set_loaded(false);
        self.as_mut().set_problem(QString::default());
        self.as_mut().set_problem_text(QString::default());
        self.replace(Vec::new(), None);
    }

    /// Plays `changes`, which turn the rows now into `new`, into the model, so a view keeps its
    /// place; with none, the rows are replaced as a whole.
    fn replace(mut self: Pin<&mut Self>, new: Vec<Row>, changes: Option<Vec<Change>>) {
        if let Some(changes) = changes {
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
        let moved = changes
            .iter()
            .any(|change| matches!(change, Change::Remove(_) | Change::Insert(_)));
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
        // a row put in or taken out moves the rules after it, and a rule's place is in its accessible name
        if moved
            && let Some((first, last, roles)) =
                changed_span(self.rust().rows.len(), &[ACCESSIBLE_ROLE])
        {
            let first = self.index(first, 0, &no_parent);
            let last = self.index(last, 0, &no_parent);
            self.as_mut().data_changed(&first, &last, &roles);
        }
    }

    fn finish(self: Pin<&mut Self>, removal: &Removal, outcome: &RemoveOutcome, label: &str) {
        let names = match outcome {
            RemoveOutcome::NeedsConfirmation { names, .. } => names.join("\n"),
            _ => String::new(),
        };
        let rule = words::row(&RowText::rule_in_outcome(label));
        let text = Message::removal_outcome(&rule, outcome)
            .map_or_else(String::new, |message| words::show(&message));
        self.removal_finished(
            i32::try_from(removal.id.0).unwrap_or(i32::MAX),
            &QString::from(keys::remove_outcome(outcome)),
            &QString::from(keys::tone(outcome.tone())),
            &QString::from(names.as_str()),
            &QString::from(text.as_str()),
        );
    }
}

impl cxx_qt::Initialize for ffi::RulesModel {
    fn initialize(mut self: Pin<&mut Self>) {
        // what the page says before the session's first event: not connected
        self.as_mut().show_status();
        let object = self.qt_thread();
        session::listen(move |event| {
            if matches!(
                event,
                Event::Connection(_)
                    | Event::Rules(_)
                    | Event::RulesBusy(_)
                    | Event::RuleRemoved { .. }
            ) {
                let event = event.clone();
                // why: a failed queue means the model is gone, and nobody is left to tell
                object.queue(move |object| object.hear(event)).ok();
            }
        });
    }
}
