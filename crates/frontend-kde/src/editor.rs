//! The rule editor (#24) as a `QAbstractListModel`: one preset's rules, in the order `USBGuard`
//! decides in, and the edits the Presets page makes to them, one rule at a time or as the whole
//! rule text (the Edit as Text page). The edits are the session's (#233), which reads the
//! connected devices for the lock-out guard first; the rules listed are the preset as the session
//! last gave it. This file converts and forwards.

use crate::text as words;
use core::pin::Pin;
use usbguard_gui_core::text::{Message, RowText, RulePage};

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{QByteArray, QHash, QHashPair_i32_QByteArray, QModelIndex, QString, QVariant};
use usbguard_gui_core::devices::Row as DeviceRow;
use usbguard_gui_core::editor::{Action, Edit, rule_problem, text_problem};
use usbguard_gui_core::rules_view::Row;
use usbguard_gui_session::{
    Answer, DeviceHandle, EditChange, EditRequest, Event, PresetsEvent, PresetsView, Problem,
    Session,
};

use crate::keys;
use crate::session;
use crate::variant::text;

/// `Qt::UserRole`, where a model's own roles start.
const USER_ROLE: i32 = 0x0100;

/// The role names the QML delegates read, in role order.
const ROLES: [&str; 14] = [
    "ruleText",
    "rawText",
    "target",
    "title",
    "maker",
    "makerLine",
    "port",
    "kindsText",
    "conditional",
    "comment",
    "sentenceName",
    "disabled",
    "targetText",
    "reachText",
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
        include!(<QtCore/QAbstractListModel>);
        type QAbstractListModel;
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        /// The rules of the preset `presetId` (`presetName`), in order: the first that matches a
        /// device decides it. `found` is false when no preset has that id. `unreadableLines` counts
        /// the lines the parser does not understand, which are kept and not listed. `presetActive`: it is
        /// the active preset; `modified`: and the rules `USBGuard` has moved away from it, which the editor
        /// says; `canApply`: Apply can be asked for from the editor now; `canEdit`: a rule can be added, changed,
        /// moved or deleted and the text saved now; `busy` is true while an edit reads the connected devices.
        /// All five are the session's. `textProblem` and `textProblemText` are
        /// what `checkText` found, as `edited`'s keys and the words for them; empty when the text can be
        /// saved. For `invalidRule`, `textProblemLine` and `textProblemColumn` are where (from
        /// 1, the column in characters), else 0. `lockoutTitle`, `lockoutText` and `lockoutConfirm` are the
        /// title of the question, what it says and the word of its button for the edit `edited` last answered with
        /// `lockout`.
        #[qobject]
        #[qml_element]
        #[base = QAbstractListModel]
        #[qproperty(QString, preset_id)]
        #[qproperty(QString, preset_name)]
        #[qproperty(bool, found)]
        #[qproperty(i32, count)]
        #[qproperty(i32, unreadable_lines)]
        #[qproperty(bool, preset_active)]
        #[qproperty(bool, modified)]
        #[qproperty(bool, can_apply)]
        #[qproperty(bool, can_edit)]
        #[qproperty(bool, busy)]
        #[qproperty(QString, text_problem)]
        #[qproperty(QString, text_problem_text)]
        #[qproperty(i32, text_problem_line)]
        #[qproperty(i32, text_problem_column)]
        #[qproperty(QString, lockout_title)]
        #[qproperty(QString, lockout_text)]
        #[qproperty(QString, lockout_confirm)]
        type PresetRules = super::PresetRulesRust;

        #[cxx_override]
        fn data(self: &PresetRules, index: &QModelIndex, role: i32) -> QVariant;

        #[cxx_override]
        fn row_count(self: &PresetRules, parent: &QModelIndex) -> i32;

        #[cxx_override]
        fn role_names(self: &PresetRules) -> QHash_i32_QByteArray;

        #[inherit]
        unsafe fn begin_reset_model(self: Pin<&mut PresetRules>);

        #[inherit]
        unsafe fn end_reset_model(self: Pin<&mut PresetRules>);

        /// An edit ended. `action` is `add`, `target`, `enabled`, `delete`, `moveUp`, `moveDown`
        /// or `text`; `key` is empty when it was saved, else `lockout` (send it again confirmed, after the question
        /// `lockoutTitle`, `lockoutText` and `lockoutConfirm` hold by then), `notFound`, `changed`, `atEdge`,
        /// `empty`, `notOneRule`, `invalidRule`, `nul`, `notDeciding`,
        /// `gone`, `tooLarge`, `tooManyRules` or `unwritable` (`text` says why,
        /// in a sentence, empty for a lock-out).
        /// `position` is the rule's place after the edit, -1 for none. A saved `text` edit says in `text` what
        /// saving means for the rules in use. `tone` says how to show it, as the shared code names how grave it is: `information`, `positive`, `warning` or `error`.
        #[qsignal]
        fn edited(
            self: Pin<&mut PresetRules>,
            action: &QString,
            key: &QString,
            position: i32,
            text: &QString,
            tone: &QString,
        );

        /// Lists the rules of this preset, read again from its file.
        #[qinvokable]
        fn open(self: Pin<&mut PresetRules>, id: &QString);

        /// A page that edits a preset opened: the session reads the presets again, since a preset file may have
        /// changed outside the app.
        #[qinvokable]
        fn opened(self: &PresetRules);

        /// Reads the presets again, as Discard does for the text the user typed.
        #[qinvokable]
        fn reload(self: Pin<&mut PresetRules>);

        /// Why a typed rule cannot be added, as `edited`'s keys, or empty when it can.
        #[qinvokable]
        fn rule_problem(self: &PresetRules, text: &QString) -> QString;

        /// The words for why a typed rule cannot be added, or empty.
        #[qinvokable]
        fn rule_problem_text(self: &PresetRules, text: &QString) -> QString;

        /// The preset's whole text as it is stored: its rules in canonical form, with its comments
        /// and blank lines.
        #[qinvokable]
        fn text(self: &PresetRules) -> QString;

        /// Checks text written for the whole preset and sets `textProblem` and
        /// `textProblemDetail`.
        #[qinvokable]
        fn check_text(self: Pin<&mut PresetRules>, text: &QString);

        /// Makes `text` the whole preset. `expected` is the text the page started from (`text()`),
        /// so a preset changed meanwhile is not overwritten; `confirmed`: the user saw the
        /// lock-out.
        #[qinvokable]
        fn save_text(
            self: Pin<&mut PresetRules>,
            text: &QString,
            expected: &QString,
            confirmed: bool,
        );

        /// Adds a typed rule after the last one.
        #[qinvokable]
        fn add_rule(self: Pin<&mut PresetRules>, text: &QString, confirmed: bool);

        /// Adds the rule Allow always writes for a connected device, in any port unless `only_port`.
        #[qinvokable]
        fn add_device(self: Pin<&mut PresetRules>, handle: i32, only_port: bool, confirmed: bool);

        /// Gives the rule at `position` the target `allow`, `block` or `reject`. `expected` is
        /// its `rawText` (the rule as stored), so an old list changes nothing; `confirmed`: the user saw the lock-out.
        #[qinvokable]
        fn set_target(
            self: Pin<&mut PresetRules>,
            position: i32,
            expected: &QString,
            target: &QString,
            confirmed: bool,
        );

        /// Enables or disables the rule at `position` (a disabled rule stays in the preset and is not
        /// applied), as `setTarget` names it.
        #[qinvokable]
        fn set_enabled(
            self: Pin<&mut PresetRules>,
            position: i32,
            expected: &QString,
            enabled: bool,
            confirmed: bool,
        );

        /// Deletes the rule at `position`, as `setTarget` names it.
        #[qinvokable]
        fn remove_rule(
            self: Pin<&mut PresetRules>,
            position: i32,
            expected: &QString,
            confirmed: bool,
        );

        /// Moves the rule at `position` one place up (`up`) or down.
        #[qinvokable]
        fn move_rule(
            self: Pin<&mut PresetRules>,
            position: i32,
            expected: &QString,
            up: bool,
            confirmed: bool,
        );
    }

    impl cxx_qt::Threading for PresetRules {}
    impl cxx_qt::Initialize for PresetRules {}
}

// why: each bool is a QML property the bridge declares, and cxx-qt wants one field apiece
#[derive(Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each bool is a QML property the bridge declares, one field apiece"
)]
pub struct PresetRulesRust {
    preset_id: QString,
    preset_name: QString,
    found: bool,
    count: i32,
    unreadable_lines: i32,
    preset_active: bool,
    modified: bool,
    can_apply: bool,
    can_edit: bool,
    busy: bool,
    text_problem: QString,
    text_problem_text: QString,
    text_problem_line: i32,
    text_problem_column: i32,
    lockout_title: QString,
    lockout_text: QString,
    lockout_confirm: QString,
    /// The presets as the session last gave them.
    view: Option<PresetsView>,
    /// The edit this list waits for: its tag, what it changes, and how a sentence names the rule it changes.
    waiting: Option<(u64, EditChange, String)>,
    /// Each rule with whether it is disabled.
    rows: Vec<(Row, bool)>,
}

/// How a sentence names the rule of the device `label`.
fn rule_named(label: &str) -> String {
    words::row(&RowText::rule_in_sentence(label, RulePage::Preset))
}

fn index_of(value: usize) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

impl ffi::PresetRules {
    fn data(&self, index: &QModelIndex, role: i32) -> QVariant {
        let Some((row, disabled)) = usize::try_from(index.row())
            .ok()
            .and_then(|at| self.rust().rows.get(at))
        else {
            return QVariant::default();
        };
        match role - USER_ROLE {
            0 => text(&row.text),
            1 => text(&row.raw),
            2 => text(keys::rule_target(row.target)),
            3 => text(&words::row(&RowText::rule_title(row, RulePage::Preset))),
            4 => text(&row.maker()),
            5 => text(&words::row(&RowText::rule_maker(row, RulePage::Preset))),
            6 => text(&row.port),
            7 => text(&words::list(
                &row.kinds
                    .iter()
                    .copied()
                    .map(Message::DeviceKind)
                    .collect::<Vec<_>>(),
            )),
            8 => QVariant::from(&row.conditional),
            9 => text(&row.comment),
            10 => text(&words::row(&RowText::rule_in_sentence(
                row.label(),
                RulePage::Preset,
            ))),
            11 => QVariant::from(disabled),
            12 => text(&words::show(&Message::rule_target(row.target))),
            13 => text(&Message::reach_text(row.reach)),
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

    /// Shows the preset's rules as the session last gave them.
    fn show(mut self: Pin<&mut Self>) {
        let id = self.preset_id().to_string();
        let rules = self.rust().view.as_ref().and_then(|view| view.rules(&id));
        let found = rules.is_some();
        let (active, modified, can_apply) = rules
            .as_ref()
            .map_or_default(|r| (r.active, r.modified, r.can_apply));
        let (can_edit, checking) = rules.as_ref().map_or_default(|r| (r.can_edit, r.checking));
        let (rows, name, unreadable) =
            rules.map_or_else(Default::default, |r| (r.rows, r.name, r.unreadable));
        let count = index_of(rows.len());
        // why: the presets are sent again when only what they are shown against changed; the same rules are
        // no reset, so the list keeps its place
        if self.rust().rows != rows {
            // SAFETY: called on this model's own QObject from the Qt thread that runs the callback; the rows are edited only after it and `end_reset_model` follows before any other call on the model, so Qt sees a reset as one bracketed change.
            unsafe { self.as_mut().begin_reset_model() };
            self.as_mut().rust_mut().rows = rows;
            // SAFETY: closes the `begin_reset_model` above on the same QObject and thread, after the one edit of the rows.
            unsafe { self.as_mut().end_reset_model() };
        }
        self.as_mut().set_preset_name(QString::from(name.as_str()));
        self.as_mut().set_found(found);
        self.as_mut().set_count(count);
        self.as_mut().set_preset_active(active);
        self.as_mut().set_modified(modified);
        self.as_mut().set_can_apply(can_apply);
        self.as_mut().set_can_edit(can_edit);
        self.as_mut().set_busy(checking);
        self.set_unreadable_lines(index_of(unreadable));
    }

    fn open(mut self: Pin<&mut Self>, id: &QString) {
        self.as_mut().set_preset_id(id.clone());
        self.show();
    }

    // why: a Qt invokable has to take self; the session it forwards to is the frontend's one
    #[expect(
        clippy::unused_self,
        reason = "a Qt invokable has to take self; the session it forwards to is the frontend's one"
    )]
    fn opened(&self) {
        session::with(Session::preset_editor_opened);
    }

    // why: a Qt invokable has to take self; the session it forwards to is the frontend's one
    #[expect(
        clippy::unused_self,
        reason = "a Qt invokable has to take self; the session it forwards to is the frontend's one"
    )]
    fn reload(self: Pin<&mut Self>) {
        session::with(Session::reload_presets);
    }

    // why: a QML invokable has to take self, though the check is the same for every list
    #[expect(
        clippy::unused_self,
        reason = "a QML invokable has to take self, though the check is the same for every list"
    )]
    fn rule_problem(&self, text: &QString) -> QString {
        QString::from(
            rule_problem(&text.to_string()).map_or("", |error| keys::problem((&error).into())),
        )
    }

    // why: as above
    #[expect(clippy::unused_self, reason = "as above")]
    fn rule_problem_text(&self, text: &QString) -> QString {
        let said = rule_problem(&text.to_string())
            .and_then(|error| Message::edit_error(&error, false))
            .map_or_else(String::new, |message| words::show(&message));
        QString::from(said.as_str())
    }

    fn text(&self) -> QString {
        let id = self.preset_id().to_string();
        let text = self.rust().view.as_ref().map(|view| view.text_of(&id));
        QString::from(text.unwrap_or_default().as_str())
    }

    fn check_text(mut self: Pin<&mut Self>, text: &QString) {
        let problem = text_problem(&text.to_string());
        let (key, said) = problem.as_ref().map_or_else(Default::default, |p| {
            let message = Message::edit_error(&p.error, true);
            (
                keys::problem((&p.error).into()),
                message.map_or_else(String::new, |m| words::show(&m)),
            )
        });
        let (line, column) = problem
            .as_ref()
            .map_or((0, 0), |p| (index_of(p.line), index_of(p.column)));
        self.as_mut().set_text_problem(QString::from(key));
        self.as_mut()
            .set_text_problem_text(QString::from(said.as_str()));
        self.as_mut().set_text_problem_line(line);
        self.set_text_problem_column(column);
    }

    /// How a sentence names the rule at `at`, as the list shows it; the rule of no device when the list has none there.
    fn rule_at(&self, at: usize) -> String {
        rule_named(self.rust().rows.get(at).map_or("", |(row, _)| row.label()))
    }

    /// Hands the edit to the session, with how a sentence names the rule it changes (`rule`), for the question a
    /// lock-out asks; one at a time for each list.
    fn start(
        mut self: Pin<&mut Self>,
        change: EditChange,
        expected: String,
        rule: String,
        confirmed: bool,
    ) {
        if self.rust().waiting.is_some() {
            return;
        }
        let request = EditRequest::new(
            self.preset_id().to_string(),
            change.clone(),
            expected,
            confirmed,
        );
        self.as_mut().rust_mut().waiting = Some((request.tag, change, rule));
        session::with(|session| session.edit_preset(request));
    }

    fn save_text(self: Pin<&mut Self>, text: &QString, expected: &QString, confirmed: bool) {
        self.start(
            EditChange::Text(text.to_string()),
            expected.to_string(),
            String::new(),
            confirmed,
        );
    }

    fn add_rule(self: Pin<&mut Self>, text: &QString, confirmed: bool) {
        self.start(
            EditChange::Add(text.to_string()),
            String::new(),
            rule_named(""),
            confirmed,
        );
    }

    fn add_device(self: Pin<&mut Self>, handle: i32, only_port: bool, confirmed: bool) {
        let handle = DeviceHandle(u32::try_from(handle).unwrap_or(u32::MAX));
        // the rule is named after the device it is for, as the session's view lists it
        let rule = rule_named(
            self.rust()
                .view
                .as_ref()
                .and_then(|view| view.devices.iter().find(|device| device.handle == handle))
                .map_or("", DeviceRow::label),
        );
        self.start(
            EditChange::Device { handle, only_port },
            String::new(),
            rule,
            confirmed,
        );
    }

    fn set_target(
        self: Pin<&mut Self>,
        position: i32,
        expected: &QString,
        target: &QString,
        confirmed: bool,
    ) {
        let at = usize::try_from(position).unwrap_or(usize::MAX);
        let rule = self.rule_at(at);
        self.start(
            EditChange::Rule(Edit::SetTarget {
                at,
                target: keys::target_named(&target.to_string()),
            }),
            expected.to_string(),
            rule,
            confirmed,
        );
    }

    fn set_enabled(
        self: Pin<&mut Self>,
        position: i32,
        expected: &QString,
        enabled: bool,
        confirmed: bool,
    ) {
        let at = usize::try_from(position).unwrap_or(usize::MAX);
        let rule = self.rule_at(at);
        self.start(
            EditChange::Rule(Edit::SetEnabled { at, enabled }),
            expected.to_string(),
            rule,
            confirmed,
        );
    }

    fn remove_rule(self: Pin<&mut Self>, position: i32, expected: &QString, confirmed: bool) {
        let at = usize::try_from(position).unwrap_or(usize::MAX);
        let rule = self.rule_at(at);
        self.start(
            EditChange::Rule(Edit::Delete { at }),
            expected.to_string(),
            rule,
            confirmed,
        );
    }

    fn move_rule(
        self: Pin<&mut Self>,
        position: i32,
        expected: &QString,
        up: bool,
        confirmed: bool,
    ) {
        let at = usize::try_from(position).unwrap_or(usize::MAX);
        let rule = self.rule_at(at);
        self.start(
            EditChange::Rule(Edit::moved(at, up)),
            expected.to_string(),
            rule,
            confirmed,
        );
    }

    /// Tells the page how its edit ended.
    fn finish(
        mut self: Pin<&mut Self>,
        action: Action,
        answer: &Answer,
        names: &[String],
        position: Option<usize>,
    ) {
        let sent = self.as_mut().rust_mut().waiting.take();
        if let (Some(Problem::Lockout), Some((_, change, rule))) = (answer.problem, sent) {
            let [title, text, confirm] = words::question(&change.lockout_question(&rule, names));
            self.as_mut()
                .set_lockout_title(QString::from(title.as_str()));
            self.as_mut().set_lockout_text(QString::from(text.as_str()));
            self.as_mut()
                .set_lockout_confirm(QString::from(confirm.as_str()));
        }
        let text = answer
            .message
            .as_ref()
            .map_or_else(String::new, words::show);
        self.edited(
            &QString::from(keys::action(action)),
            &QString::from(keys::answer(answer, "")),
            position.map_or(-1, index_of),
            &QString::from(text.as_str()),
            &QString::from(keys::tone(answer.tone)),
        );
    }

    /// Runs on the GUI thread: takes in one event of the session's.
    fn hear(mut self: Pin<&mut Self>, event: PresetsEvent) {
        match event {
            PresetsEvent::Library(view) => {
                self.as_mut().rust_mut().view = Some(view);
                self.show();
            }
            PresetsEvent::Edited {
                tag,
                action,
                answer,
                names,
                position,
            } if self
                .rust()
                .waiting
                .as_ref()
                .is_some_and(|(waiting, _, _)| *waiting == tag) =>
            {
                self.finish(action, &answer, &names, position);
            }
            _ => {}
        }
    }
}

impl cxx_qt::Initialize for ffi::PresetRules {
    fn initialize(self: Pin<&mut Self>) {
        let object = self.qt_thread();
        session::listen(move |event| {
            if let Event::Presets(
                event @ (PresetsEvent::Library(_) | PresetsEvent::Edited { .. }),
            ) = event
            {
                let event = event.clone();
                // why: a failed queue means the object is gone, and nobody is left to tell
                object.queue(move |object| object.hear(event)).ok();
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use usbguard_gui_core::text::pages::{Fixed, presets};

    use super::*;

    fn word(fixed: presets::Fixed) -> String {
        words::show(&Message::Fixed(Fixed::Presets(fixed)))
    }

    /// What the bridge hands the page as `lockoutTitle`, `lockoutText` and `lockoutConfirm`.
    fn asked(change: &EditChange, rule: &str) -> [String; 3] {
        words::question(&change.lockout_question(rule, &["USB Keyboard".to_owned()]))
    }

    #[test]
    fn a_lock_out_asks_the_question_of_the_edit_that_was_sent() {
        let rule = rule_named("Receiver");
        let [title, text, confirm] = asked(&EditChange::Rule(Edit::Delete { at: 0 }), &rule);
        assert_eq!(
            title,
            words::show(&Message::lockout_change_title(Action::Delete, false))
        );
        assert!(
            text.contains(&rule) && text.contains("USB Keyboard"),
            "{text}"
        );
        assert_eq!(confirm, word(presets::Fixed::DeleteAnyway));

        let enable = EditChange::Rule(Edit::SetEnabled {
            at: 0,
            enabled: true,
        });
        let [title, _, confirm] = asked(&enable, &rule);
        assert_eq!(
            title,
            words::show(&Message::lockout_change_title(Action::Enabled, true))
        );
        assert_eq!(confirm, word(presets::Fixed::EnableAnyway));

        // the whole text is asked about as itself, and names no rule
        let [title, text, confirm] = asked(&EditChange::Text(String::new()), "");
        assert_eq!(title, words::show(&Message::LockoutPresetTextTitle));
        assert!(text.contains("USB Keyboard"), "{text}");
        assert_eq!(confirm, word(presets::Fixed::SaveAnyway));
    }
}
