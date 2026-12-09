//! The first-run assistant as a `QObject` that is also the list of devices to choose from (a
//! `QAbstractListModel`). The assistant is the session's (#233): it lists the devices, reviews the
//! choice, writes the rules, looks for and settles an interrupted change, and says which first-run
//! page the state calls for; this file keeps the list with what is ticked, converts and forwards.
//!
//! The commands the guide pages show are only text, core's with the rest of what such a page says
//! ([`explained`](ffi::PolicySetup::explained)); nothing here runs one. A change goes through the
//! helper, one password prompt, whenever it is installed, and otherwise to the daemon, one prompt per
//! write (ADR 0015); `prompts` says which before it starts.

use crate::text as words;
use core::pin::Pin;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{
    QByteArray, QHash, QHashPair_i32_QByteArray, QList, QModelIndex, QString, QVariant,
};
use usbguard_gui_core::first_run::{
    CallOut, Candidate, Interrupted, Offer, Review, Selection, WayOut, Work,
};
use usbguard_gui_core::text::{Message, RowText};
use usbguard_gui_session::{Answer, Event, FirstRunEvent, Guide, Session};

use crate::keys;
use crate::session;
use crate::variant::{ToVariant, changed_span};

/// `Qt::UserRole`, where a model's own roles start.
const USER_ROLE: i32 = 0x0100;

/// The role that says whether a row's box can be ticked, which changes with what runs.
const TICKABLE_ROLE: i32 = USER_ROLE + 9;

/// The role names the QML delegates read, in role order.
const ROLES: [&str; 14] = [
    "handle",
    "title",
    "maker",
    "makerLine",
    "kindName",
    "kindIcon",
    "port",
    "callOut",
    "callOutWarns",
    "tickable",
    "chosen",
    "rule",
    "details",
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
        /// The first-run assistant. The list is the connected devices to choose from while the policy is
        /// empty. `busy` is true while a job runs, `applying` while the rules are written, both as the session says.
        /// `rules`, `ruleCount` and `prompts` describe the choice now: the rules that would be written
        /// (one per line) and how many password prompts writing them costs. What the page offers now is
        /// core's answer (`first_run::Offer`): `canApply`, `canSkip` (Not now), the row's `tickable`, and
        /// `lockoutWarning`, the warning that the choice would leave no keyboard or mouse (empty when
        /// there is nothing to warn of). `pending` is empty, or what is live after an interrupted change, in words;
        /// `restoreLine` and `finishLine` say what each way out leaves and costs, and `restoreLockout` and
        /// `finishLockout` what it warns of (empty for nothing), all core's (`Interrupted::explained`). `guide` is the first-run page the
        /// state calls for (`notInstalled`, `notRunning`, `incompatible`, `readsDenied`,
        /// `checking`, `interrupted`, `generate`), empty when the pages of the window apply;
        /// `journalError` says why the record of an interrupted change cannot be read, if it cannot.
        #[qobject]
        #[qml_element]
        #[base = QAbstractListModel]
        #[qproperty(bool, busy)]
        #[qproperty(QString, rules)]
        #[qproperty(i32, rule_count)]
        #[qproperty(i32, prompts)]
        #[qproperty(bool, applying)]
        #[qproperty(bool, can_apply)]
        #[qproperty(bool, can_skip)]
        #[qproperty(QString, lockout_warning)]
        #[qproperty(QString, pending)]
        #[qproperty(QString, restore_line)]
        #[qproperty(QString, finish_line)]
        #[qproperty(QString, restore_lockout)]
        #[qproperty(QString, finish_lockout)]
        #[qproperty(QString, guide)]
        #[qproperty(QString, journal_error)]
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

        /// The devices were listed. `result` is `ok`, or `notEmpty` (the daemon has rules now, and the
        /// session reads them again by itself), `denied`, `notRunning` or `error`; `text` says in words
        /// what the page tells the user, empty when it tells nothing. `tone` says how to show it, as the shared code names how grave it is: `information`, `positive`, `warning` or `error`.
        #[qsignal]
        fn load_done(self: Pin<&mut PolicySetup>, result: &QString, text: &QString, tone: &QString);

        /// The rules for the choice were reviewed; `result`, `text` and `tone` as for `loadDone`.
        #[qsignal]
        fn review_done(
            self: Pin<&mut PolicySetup>,
            result: &QString,
            text: &QString,
            tone: &QString,
        );

        /// Generating ended. `result` is `done`, `lockout` (nothing was written), `nothingChosen`,
        /// `notEmpty`, `pending`, `journal`, `denied`, `notRunning` or `error`. `text` says in
        /// words what the page tells the user, empty when it tells nothing, and `tone` how, as for
        /// `loadDone`. `unfinished`: some writes went through and a journal is kept.
        /// `prompts`: the password prompts it took. The session takes the next step by itself: it reads
        /// the policy again or looks for an interrupted change, and `guide` follows.
        #[qsignal]
        fn generate_done(
            self: Pin<&mut PolicySetup>,
            result: &QString,
            text: &QString,
            tone: &QString,
            unfinished: bool,
            prompts: i32,
        );

        /// Looking for an interrupted change ended: `result` is `ok` (see `pending`), `journal`,
        /// `denied`, `notRunning` or `error`. `text` says in words why the record of an unfinished
        /// change cannot be read, for `journal`; else empty.
        #[qsignal]
        fn pending_checked(self: Pin<&mut PolicySetup>, result: &QString, text: &QString);

        /// Settling an interrupted change ended; `result` is as for `generateDone` (`lockout`: the way would leave no
        /// keyboard or mouse, and the session asks, `SessionQuestion` of `settle`), and `text` says in words what the
        /// page tells the user, empty when it tells nothing, with `tone` as for `loadDone`. Once the change is
        /// settled the session looks again and reads the policy again by itself.
        #[qsignal]
        fn settle_done(
            self: Pin<&mut PolicySetup>,
            result: &QString,
            text: &QString,
            tone: &QString,
        );

        /// The window shows the section `section` (named as for `pageOver`), which the user chose: the session
        /// lists the rules again for the Rules page and the devices to choose from when the first run's page
        /// comes up over the section, not when it was over the section shown before. It lists those devices by itself when `guide` comes to `generate`.
        #[qinvokable]
        fn section_shown(self: &PolicySetup, section: &QString);

        /// Tick or untick a device. A root hub cannot be unticked.
        #[qinvokable]
        fn set_checked(self: Pin<&mut PolicySetup>, row: i32, checked: bool);

        /// Write the rules for the ticked devices and allow them now.
        #[qinvokable]
        fn generate(self: Pin<&mut PolicySetup>);

        /// Look again for a journal an interrupted change left and read the policy again.
        #[qinvokable]
        fn retry(self: Pin<&mut PolicySetup>);

        /// Settle the journal: `restore` the old rules or finish the change.
        #[qinvokable]
        fn settle(self: Pin<&mut PolicySetup>, restore: bool);

        /// The user skipped writing a first policy: the guide leaves that page until the next
        /// connection.
        #[qinvokable]
        fn skip(self: Pin<&mut PolicySetup>);

        /// The guide page the window shows in place of the section `section` (`devices`, `rules`, `presets`,
        /// `ports`, `activity`, `settings`, `about`), as `guide` names it; empty when the section's own page shows.
        #[qinvokable]
        fn page_over(self: &PolicySetup, section: &QString) -> QString;

        /// What the guide page over the section `section` says, when it is one that explains a state of the
        /// connection (`notInstalled`, `notRunning`, `incompatible`, `readsDenied`): a JS object `{title, icon,
        /// heading, explanation, pieces}` with its commands to copy and lines of text in order (`Content` in
        /// `variant.rs`). Null when another page shows.
        #[qinvokable]
        fn explained(self: &PolicySetup, section: &QString) -> QVariant;
    }

    impl cxx_qt::Threading for PolicySetup {}
    impl cxx_qt::Initialize for PolicySetup {}
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is a property of the QObject the page binds to"
)]
#[derive(Default)]
pub struct PolicySetupRust {
    busy: bool,
    /// What of the first run runs, as the session last said.
    work: Work,
    rules: QString,
    rule_count: i32,
    prompts: i32,
    applying: bool,
    can_apply: bool,
    can_skip: bool,
    lockout_warning: QString,
    /// What the latest choice would write, which the offer goes by.
    review: Option<Review>,
    pending: QString,
    restore_line: QString,
    finish_line: QString,
    restore_lockout: QString,
    finish_lockout: QString,
    guide: QString,
    /// The page the session last said the state calls for, which `guide` names.
    shown: Guide,
    journal_error: QString,
    choice: Selection,
}

fn text(value: &str) -> QVariant {
    QVariant::from(&QString::from(value))
}

/// What to tell of an answer, in words; empty when there is nothing to tell.
fn said(answer: &Answer) -> QString {
    QString::from(
        answer
            .message
            .as_ref()
            .map_or_else(String::new, |message: &Message| words::show(message))
            .as_str(),
    )
}

/// How what the answer tells is shown, as the QML names it.
fn tone(answer: &Answer) -> QString {
    QString::from(keys::tone(answer.tone))
}

fn count(value: usize) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

impl ffi::PolicySetup {
    fn data(&self, index: &QModelIndex, role: i32) -> QVariant {
        let Some((c, checked)) = usize::try_from(index.row())
            .ok()
            .and_then(|at| self.rust().choice.entries().get(at))
        else {
            return QVariant::default();
        };
        match role - USER_ROLE {
            0 => QVariant::from(&i32::try_from(c.row.handle.0).unwrap_or(i32::MAX)),
            1 => text(&words::row(&RowText::candidate_title(c))),
            2 => text(&c.maker()),
            3 => text(&words::row(&RowText::candidate_maker(c))),
            4 => text(&words::show(&Message::DeviceKind(c.row.kind()))),
            5 => text(c.row.kind().icon()),
            6 => text(&c.row.port),
            7 => text(
                &c.call_out()
                    .map_or_else(String::new, |note| words::show(&Message::call_out(note))),
            ),
            8 => QVariant::from(&c.call_out().is_some_and(CallOut::warns)),
            9 => QVariant::from(&self.offer().may_tick(c)),
            10 => QVariant::from(checked),
            11 => text(&c.rule),
            12 => text(&words::show(&Message::candidate_details(c))),
            13 => text(&words::show(&Message::candidate_accessible(c))),
            _ => QVariant::default(),
        }
    }

    fn row_count(&self, _parent: &QModelIndex) -> i32 {
        count(self.rust().choice.entries().len())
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

    fn explained(&self, section: &QString) -> QVariant {
        let section = keys::section_named(&section.to_string());
        self.rust()
            .shown
            .over(section)
            .explained()
            .map_or_else(QVariant::default, |explained| {
                explained.content().to_variant()
            })
    }

    fn page_over(&self, section: &QString) -> QString {
        let section = keys::section_named(&section.to_string());
        QString::from(keys::guide(self.rust().shown.over(section)))
    }

    // why: a Qt invokable has to take self; the session it forwards to is the frontend's one
    #[expect(
        clippy::unused_self,
        reason = "a Qt invokable has to take self; the session it forwards to is the frontend's one"
    )]
    fn section_shown(&self, section: &QString) {
        let section = keys::section_named(&section.to_string());
        session::with(|session| session.section_shown(section));
    }

    fn set_checked(mut self: Pin<&mut Self>, row: i32, checked: bool) {
        let Ok(at) = usize::try_from(row) else {
            return;
        };
        let Some(chosen) = self.as_mut().rust_mut().choice.set_chosen(at, checked) else {
            return;
        };
        let index = self.index(row, 0, &QModelIndex::default());
        self.as_mut()
            .data_changed(&index, &index, &QList::<i32>::default());
        session::with(|session| session.review_choice(chosen));
    }

    fn generate(self: Pin<&mut Self>) {
        let chosen = self.rust().choice.chosen();
        session::with(|session| session.generate_policy(chosen));
    }

    // why: a Qt invokable has to take self; the session it forwards to is the frontend's one
    #[expect(
        clippy::unused_self,
        reason = "a Qt invokable has to take self; the session it forwards to is the frontend's one"
    )]
    fn retry(self: Pin<&mut Self>) {
        session::with(Session::retry_interrupted);
    }

    // why: a Qt invokable has to take self; the session it forwards to is the frontend's one
    #[expect(
        clippy::unused_self,
        reason = "a Qt invokable has to take self; the session it forwards to is the frontend's one"
    )]
    fn settle(self: Pin<&mut Self>, restore: bool) {
        session::with(|session| session.settle_interrupted(restore));
    }

    // why: a Qt invokable has to take self; the session it forwards to is the frontend's one
    #[expect(
        clippy::unused_self,
        reason = "a Qt invokable has to take self; the session it forwards to is the frontend's one"
    )]
    fn skip(self: Pin<&mut Self>) {
        session::with(Session::skip_first_run);
    }

    fn loaded(mut self: Pin<&mut Self>, answer: &Answer, candidates: Vec<(Candidate, bool)>) {
        // SAFETY: called on this model's own QObject from the Qt thread that runs the callback; the rows are edited only after it and `end_reset_model` follows before any other call on the model, so Qt sees a reset as one bracketed change.
        unsafe { self.as_mut().begin_reset_model() };
        self.as_mut().rust_mut().choice = Selection::new(candidates);
        // SAFETY: closes the `begin_reset_model` above on the same QObject and thread, after the one edit of the rows.
        unsafe { self.as_mut().end_reset_model() };
        self.load_done(
            &QString::from(keys::answer(answer, "ok")),
            &said(answer),
            &tone(answer),
        );
    }

    fn reviewed(mut self: Pin<&mut Self>, answer: &Answer, review: Option<&Review>) {
        self.as_mut().rust_mut().review = review.cloned();
        self.as_mut().show_offer();
        let (rules, prompts) = review.map_or_else(Default::default, |review| {
            (review.rules.clone(), review.prompts)
        });
        self.as_mut()
            .set_rules(QString::from(rules.join("\n").as_str()));
        self.as_mut().set_rule_count(count(rules.len()));
        self.as_mut().set_prompts(count(prompts));
        self.review_done(
            &QString::from(keys::answer(answer, "ok")),
            &said(answer),
            &tone(answer),
        );
    }

    /// What core says the page offers now, from the latest review and what runs.
    fn offer(&self) -> Offer {
        let rust = self.rust();
        Offer::of(rust.review.as_ref(), rust.work)
    }

    /// Shows what the page offers now: Apply, Not now, the warning of a lock-out, and which boxes can be ticked.
    fn show_offer(mut self: Pin<&mut Self>) {
        let offer = self.offer();
        self.as_mut().set_can_apply(offer.apply);
        self.as_mut().set_can_skip(offer.skip);
        self.as_mut().set_applying(offer.waiting);
        self.as_mut().set_lockout_warning(QString::from(
            offer.lockout.as_ref().map_or_default(words::show).as_str(),
        ));
        let rows = self.rust().choice.entries().len();
        if let Some((first, last, roles)) = changed_span(rows, &[TICKABLE_ROLE]) {
            let no_parent = QModelIndex::default();
            let (first, last) = (
                self.index(first, 0, &no_parent),
                self.index(last, 0, &no_parent),
            );
            self.as_mut().data_changed(&first, &last, &roles);
        }
    }

    fn show_pending(mut self: Pin<&mut Self>, left: Option<&Interrupted>) {
        let Some(left) = left else {
            self.as_mut().set_pending(QString::default());
            return;
        };
        // what is live and what each way out says and warns of are core's
        let explained = left.explained();
        let warning = |way: &WayOut| {
            QString::from(
                way.warning
                    .as_ref()
                    .map_or_else(String::new, words::show)
                    .as_str(),
            )
        };
        self.as_mut()
            .set_restore_line(QString::from(words::show(&explained.restore.line).as_str()));
        self.as_mut()
            .set_finish_line(QString::from(words::show(&explained.finish.line).as_str()));
        self.as_mut()
            .set_restore_lockout(warning(&explained.restore));
        self.as_mut().set_finish_lockout(warning(&explained.finish));
        self.set_pending(QString::from(words::show(&explained.live).as_str()));
    }

    /// Runs on the GUI thread: takes in one event of the session's.
    fn hear(mut self: Pin<&mut Self>, event: FirstRunEvent) {
        match event {
            FirstRunEvent::Busy(work) => {
                self.as_mut().rust_mut().work = work;
                self.as_mut().set_busy(work.busy());
                self.show_offer();
            }
            FirstRunEvent::Loaded { answer, candidates } => self.loaded(&answer, candidates),
            FirstRunEvent::Reviewed { answer, review } => self.reviewed(&answer, review.as_ref()),
            FirstRunEvent::Generated {
                answer,
                unfinished,
                prompts,
            } => {
                self.generate_done(
                    &QString::from(keys::answer(&answer, "done")),
                    &said(&answer),
                    &tone(&answer),
                    unfinished,
                    count(prompts),
                );
            }
            FirstRunEvent::Checked {
                answer,
                interrupted,
            } => {
                self.as_mut().show_pending(interrupted.as_ref());
                let journal = answer
                    .journal_problem()
                    .map_or_else(String::new, words::show);
                self.as_mut()
                    .set_journal_error(QString::from(journal.as_str()));
                self.pending_checked(&QString::from(keys::answer(&answer, "ok")), &said(&answer));
            }
            FirstRunEvent::Settled { answer } => {
                self.settle_done(
                    &QString::from(keys::answer(&answer, "done")),
                    &said(&answer),
                    &tone(&answer),
                );
            }
        }
    }
}

impl cxx_qt::Initialize for ffi::PolicySetup {
    fn initialize(mut self: Pin<&mut Self>) {
        // what the page offers before the session's first event
        self.as_mut().show_offer();
        let object = self.qt_thread();
        session::listen(move |event| match event {
            Event::FirstRun(event) => {
                let event = event.clone();
                // why: a failed queue means the object is gone, and nobody is left to tell
                object.queue(move |object| object.hear(event)).ok();
            }
            Event::Guide(guide) => {
                let guide = *guide;
                // why: as above
                object
                    .queue(move |mut object| {
                        // the page first: a handler of `guideChanged` asks `pageOver`
                        object.as_mut().rust_mut().shown = guide;
                        object.set_guide(QString::from(keys::guide(guide)));
                    })
                    .ok();
            }
            _ => {}
        });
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
    fn the_role_that_changes_with_what_runs_is_the_tickable_one() {
        let at = usize::try_from(TICKABLE_ROLE - USER_ROLE).expect("a role of the model");
        assert_eq!(ROLES.get(at), Some(&"tickable"));
    }

    #[test]
    fn delegate_requires_only_roles_of_the_model() {
        let required = delegate_requirements();
        assert!(required.contains(&"tickable"), "the delegate was not found");
        for name in required {
            // `index` is the one required property a view supplies itself
            assert!(
                name == "index" || ROLES.contains(&name),
                "the delegate requires {name}, which no role of PolicySetup names"
            );
        }
    }
}
