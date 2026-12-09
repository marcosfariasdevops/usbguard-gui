//! The rule editor (#24) as a `QAbstractListModel`: one preset's rules, in the order `USBGuard`
//! decides in, and the edits the Presets page makes to them, one rule at a time or as the whole
//! rule text (the Edit as Text page). The edits are the session's (#233), which reads the
//! connected devices for the lock-out guard first; the rules listed are the preset as the session
//! last gave it. This file converts and forwards.

use crate::text as words;
use core::pin::Pin;
use usbguard_gui_core::mark::Mark;
use usbguard_gui_core::text::{Message, RowText, RulePage};

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{QByteArray, QHash, QHashPair_i32_QByteArray, QModelIndex, QString, QVariant};
use usbguard_gui_core::editor::{Action, AddForm, Allowed, Edit, RuleOffer, TextEditor};
use usbguard_gui_core::rule::Target;
use usbguard_gui_core::rules_view::Row;
use usbguard_gui_session::{
    Answer, DeviceHandle, EditChange, EditRequest, Event, PresetRules, PresetsEvent, PresetsView,
    Session,
};

use crate::keys;
use crate::session;
use crate::variant::{changed_span, list, map, text};

/// `Qt::UserRole`, where a model's own roles start.
const USER_ROLE: i32 = 0x0100;

/// The role names the QML delegates read, in role order.
const ROLES: [&str; 15] = [
    "ruleText",
    "rawText",
    "target",
    "title",
    "maker",
    "makerLine",
    "sentenceName",
    "disabled",
    "decision",
    "details",
    "accessibleName",
    "canMoveUp",
    "canMoveDown",
    "targets",
    "markIcon",
];

/// The roles of what a row offers that change with whether the preset can be edited now; Change to's targets do not.
const OFFER_ROLES: [i32; 2] = [USER_ROLE + 11, USER_ROLE + 12];

#[cxx_qt::bridge]
mod ffi {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qmodelindex.h");
        type QModelIndex = cxx_qt_lib::QModelIndex;
        include!("cxx-qt-lib/qvariant.h");
        type QVariant = cxx_qt_lib::QVariant;
        include!("cxx-qt-lib/qlist.h");
        type QList_i32 = cxx_qt_lib::QList<i32>;
        include!("cxx-qt-lib/qhash.h");
        type QHash_i32_QByteArray = cxx_qt_lib::QHash<cxx_qt_lib::QHashPair_i32_QByteArray>;
        include!(<QtCore/QAbstractListModel>);
        type QAbstractListModel;
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        /// The rules of the preset `presetId` (`presetName`), in order: the first that matches a
        /// device decides it. `found` is false when no preset has that id. `unreadableLines` counts
        /// the lines the parser does not understand, which are kept and not listed. `modified`: it is the active preset
        /// and the rules `USBGuard` has moved away from it, which the editor says; `canApply`: Apply can be asked for from the editor now; `canEdit`: a rule can be added, changed,
        /// moved or deleted and the text saved now; `busy` is true while an edit reads the connected devices.
        /// All four are the session's. A row offers Move up and down (`canMoveUp`, `canMoveDown`) and Change to's
        /// `targets` (`[{key, text, checked}]`), the session's (`PresetRules::offer`). The text page's state is
        /// core's (`TextEditor`), from what `typeText` was last given against what `loadText` loaded: `unsaved`
        /// when they differ, `canSave`, `canDiscard`, `canApplyText` and `modifiedNotice`; `textProblem` and
        /// `textProblemText` are why the text cannot be saved, as `edited`'s keys and the words for them, empty
        /// when it can; for `invalidRule`, `textProblemLine` and `textProblemColumn` are where (from 1, the column
        /// in characters), else 0. An edit that would leave no keyboard or mouse waits for the session's
        /// question (`SessionQuestion` of `edit`) before `edited` answers it.
        #[qobject]
        #[qml_element]
        #[base = QAbstractListModel]
        #[qproperty(QString, preset_id)]
        #[qproperty(QString, preset_name)]
        #[qproperty(bool, found)]
        #[qproperty(i32, count)]
        #[qproperty(i32, unreadable_lines)]
        #[qproperty(bool, modified)]
        #[qproperty(bool, can_apply)]
        #[qproperty(bool, can_edit)]
        #[qproperty(bool, busy)]
        #[qproperty(QString, text_problem)]
        #[qproperty(QString, text_problem_text)]
        #[qproperty(i32, text_problem_line)]
        #[qproperty(i32, text_problem_column)]
        #[qproperty(bool, unsaved)]
        #[qproperty(bool, can_save)]
        #[qproperty(bool, can_discard)]
        #[qproperty(bool, can_apply_text)]
        #[qproperty(bool, modified_notice)]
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

        #[inherit]
        fn index(self: &PresetRules, row: i32, column: i32, parent: &QModelIndex) -> QModelIndex;

        #[inherit]
        #[cxx_name = "dataChanged"]
        fn data_changed(
            self: Pin<&mut PresetRules>,
            top_left: &QModelIndex,
            bottom_right: &QModelIndex,
            roles: &QList_i32,
        );

        /// An edit ended. `action` is `add`, `target`, `enabled`, `delete`, `moveUp`, `moveDown`
        /// or `text`; `key` is empty when it was saved, else `lockout` (the user cancelled the session's question),
        /// `notFound`, `changed`, `atEdge`,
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

        /// How Add rule's form opens with `devices` connected devices listed, `connected` when they can be read:
        /// `{typed}`, true for a typed rule, else From a device with the first one chosen. Core's (`AddForm`).
        #[qinvokable]
        fn add_form(self: &PresetRules, devices: i32, connected: bool) -> QVariant;

        /// What Add rule's form offers as it is filled in (`typed`, the `rule` typed, the `device` chosen of
        /// `devices`, -1 for none), while the devices can be read (`connected`) and the preset edited (`canEdit`):
        /// `{fromDevice, deviceFields, ruleField, problem, canAdd}`, `problem` the words of why the rule typed
        /// cannot be added, empty for none. Core's (`AddForm::state`). Every value it goes by is an argument, so a
        /// binding follows each.
        #[qinvokable]
        fn add_state(
            self: &PresetRules,
            typed: bool,
            rule: &QString,
            device: i32,
            devices: i32,
            connected: bool,
            can_edit: bool,
        ) -> QVariant;

        /// The preset's whole text as it is stored, taken as the text page's start: its rules in canonical form,
        /// with its comments and blank lines.
        #[qinvokable]
        fn load_text(self: Pin<&mut PresetRules>) -> QString;

        /// What is typed in the text page now; the page's state follows.
        #[qinvokable]
        fn type_text(self: Pin<&mut PresetRules>, text: &QString);

        /// Makes what is typed the whole preset, so long as it still holds what `loadText` loaded.
        #[qinvokable]
        fn save_text(self: Pin<&mut PresetRules>);

        /// The text page takes `text`: its save went through and the preset keeps it in this form.
        #[qsignal]
        fn text_loaded(self: Pin<&mut PresetRules>, text: &QString);

        /// Adds a typed rule after the last one.
        #[qinvokable]
        fn add_rule(self: Pin<&mut PresetRules>, text: &QString);

        /// Adds the rule Allow always writes for a connected device, in any port unless `only_port`.
        #[qinvokable]
        fn add_device(self: Pin<&mut PresetRules>, handle: i32, only_port: bool);

        /// Gives the rule at `position` the target `allow`, `block` or `reject`. `expected` is
        /// its `rawText` (the rule as stored), so an old list changes nothing.
        #[qinvokable]
        fn set_target(
            self: Pin<&mut PresetRules>,
            position: i32,
            expected: &QString,
            target: &QString,
        );

        /// Enables or disables the rule at `position` (a disabled rule stays in the preset and is not
        /// applied), as `setTarget` names it.
        #[qinvokable]
        fn set_enabled(
            self: Pin<&mut PresetRules>,
            position: i32,
            expected: &QString,
            enabled: bool,
        );

        /// Deletes the rule at `position`, as `setTarget` names it.
        #[qinvokable]
        fn remove_rule(self: Pin<&mut PresetRules>, position: i32, expected: &QString);

        /// Moves the rule at `position` one place up (`up`) or down.
        #[qinvokable]
        fn move_rule(self: Pin<&mut PresetRules>, position: i32, expected: &QString, up: bool);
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
    modified: bool,
    can_apply: bool,
    can_edit: bool,
    busy: bool,
    text_problem: QString,
    text_problem_text: QString,
    text_problem_line: i32,
    text_problem_column: i32,
    unsaved: bool,
    can_save: bool,
    can_discard: bool,
    can_apply_text: bool,
    modified_notice: bool,
    /// What the text page typed against the text it loaded.
    editor: TextEditor,
    /// What the preset allows of its editor now.
    allowed: Allowed,
    /// The presets as the session last gave them.
    view: Option<PresetsView>,
    /// The tag of the edit this list waits for.
    waiting: Option<u64>,
    /// Each rule with whether it is disabled.
    rows: Vec<(Row, bool)>,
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
            6 => text(&words::row(&RowText::rule_in_sentence(
                row.label(),
                RulePage::Preset,
            ))),
            7 => QVariant::from(disabled),
            // what the rule does and the facts in its line are core's; empty when it has none
            8 => text(&words::show(&Message::preset_rule_decision(row))),
            9 => text(
                &Message::preset_rule_details(row, *disabled)
                    .as_ref()
                    .map_or_else(String::new, words::show),
            ),
            // the rule's place in the order is part of its name, from 1; a move resets the model
            10 => text(&words::show(&Message::preset_rule_accessible(
                row,
                usize::try_from(index.row()).map_or(0, |at| at + 1),
                *disabled,
            ))),
            // what the row offers is core's, from its place and what the session allows
            11 => QVariant::from(&self.offer(index.row()).move_up),
            12 => QVariant::from(&self.offer(index.row()).move_down),
            13 => list(self.offer(index.row()).targets.iter().map(|choice| {
                map([
                    ("key", text(keys::rule_target(Some(choice.target)))),
                    (
                        "markIcon",
                        text(keys::mark_icon(Mark::of_target(Some(choice.target)))),
                    ),
                    ("text", text(&words::show(&choice.words))),
                    ("checked", QVariant::from(&choice.chosen)),
                ])
            })),
            14 => text(keys::mark_icon(Mark::of_target(row.target))),
            _ => QVariant::default(),
        }
    }

    /// What the row at `row` offers now.
    fn offer(&self, row: i32) -> RuleOffer {
        let rust = self.rust();
        let at = usize::try_from(row).unwrap_or(usize::MAX);
        let target = rust.rows.get(at).and_then(|(row, _)| row.target);
        RuleOffer::of(at, rust.rows.len(), target, rust.allowed)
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
        let (modified, can_apply) = rules.as_ref().map_or_default(|r| (r.modified, r.can_apply));
        let (can_edit, checking) = rules.as_ref().map_or_default(|r| (r.can_edit, r.checking));
        let allowed = rules.as_ref().map_or_default(PresetRules::allowed);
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
        if self.rust().allowed != allowed {
            self.as_mut().rust_mut().allowed = allowed;
            let rows = self.rust().rows.len();
            if let Some((first, last, roles)) = changed_span(rows, &OFFER_ROLES) {
                let no_parent = QModelIndex::default();
                let (first, last) = (
                    self.index(first, 0, &no_parent),
                    self.index(last, 0, &no_parent),
                );
                self.as_mut().data_changed(&first, &last, &roles);
            }
        }
        self.as_mut().show_text();
        self.as_mut().set_preset_name(QString::from(name.as_str()));
        self.as_mut().set_found(found);
        self.as_mut().set_count(count);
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

    /// Shows what the text page offers now, from what it typed and what the preset allows.
    fn show_text(mut self: Pin<&mut Self>) {
        let state = self.rust().editor.state(self.rust().allowed);
        let problem = state.problem.as_ref();
        let key = problem.map_or("", |p| keys::problem((&p.error).into()));
        let said = state
            .problem_words()
            .map_or_else(String::new, |message| words::show(&message));
        let (line, column) = state.problem_at().unwrap_or_default();
        self.as_mut().set_text_problem(QString::from(key));
        self.as_mut()
            .set_text_problem_text(QString::from(said.as_str()));
        self.as_mut().set_text_problem_line(index_of(line));
        self.as_mut().set_text_problem_column(index_of(column));
        self.as_mut().set_unsaved(state.changed);
        self.as_mut().set_can_save(state.save);
        self.as_mut().set_can_discard(state.discard);
        self.as_mut().set_can_apply_text(state.apply);
        self.set_modified_notice(state.modified_notice);
    }

    /// The preset's text as the session last gave it.
    fn stored_text(&self) -> String {
        let id = self.preset_id().to_string();
        self.rust()
            .view
            .as_ref()
            .map_or_default(|view| view.text_of(&id))
    }

    fn load_text(mut self: Pin<&mut Self>) -> QString {
        let stored = self.stored_text();
        self.as_mut().rust_mut().editor.load(&stored);
        self.show_text();
        QString::from(stored.as_str())
    }

    fn type_text(mut self: Pin<&mut Self>, text: &QString) {
        let typed = text.to_string();
        if self.rust().editor.typed() == typed {
            return;
        }
        self.as_mut().rust_mut().editor.set_typed(&typed);
        self.show_text();
    }

    // why: a QML invokable has to take self, though the form is the same for every list
    #[expect(
        clippy::unused_self,
        reason = "a QML invokable has to take self, though the form is the same for every list"
    )]
    fn add_form(&self, devices: i32, connected: bool) -> QVariant {
        let form = AddForm::new(connected, usize::try_from(devices).unwrap_or(0));
        map([("typed", QVariant::from(&form.typed))])
    }

    fn add_state(
        &self,
        typed: bool,
        rule: &QString,
        device: i32,
        devices: i32,
        connected: bool,
        can_edit: bool,
    ) -> QVariant {
        let mut form = AddForm::new(connected, usize::try_from(devices).unwrap_or(0));
        form.typed = typed;
        form.rule = rule.to_string();
        form.device = usize::try_from(device).ok();
        let state = form.state(Allowed {
            edit: can_edit,
            ..self.rust().allowed
        });
        map([
            ("fromDevice", QVariant::from(&state.from_device)),
            ("deviceFields", QVariant::from(&state.device_fields)),
            ("ruleField", QVariant::from(&state.rule_field)),
            (
                "problem",
                text(&state.problem.as_ref().map_or_else(String::new, words::show)),
            ),
            ("canAdd", QVariant::from(&state.add)),
        ])
    }

    /// The label of the rule at `at`, as its row shows it; empty when the list has none there.
    fn rule_at(&self, at: usize) -> String {
        self.rust()
            .rows
            .get(at)
            .map_or_else(String::new, |(row, _)| row.label().to_owned())
    }

    /// Hands the edit to the session, with the label of the rule it changes (`rule`), for the question a lock-out
    /// asks; one at a time for each list.
    fn start(mut self: Pin<&mut Self>, change: EditChange, expected: String, rule: String) {
        if self.rust().waiting.is_some() {
            return;
        }
        let request = EditRequest::new(self.preset_id().to_string(), change, expected, rule);
        self.as_mut().rust_mut().waiting = Some(request.tag);
        session::with(|session| session.edit_preset(request));
    }

    fn save_text(self: Pin<&mut Self>) {
        let editor = &self.rust().editor;
        let (typed, original) = (editor.typed().to_owned(), editor.original().to_owned());
        self.start(EditChange::Text(typed), original, String::new());
    }

    fn add_rule(self: Pin<&mut Self>, text: &QString) {
        self.start(
            EditChange::Add(text.to_string()),
            String::new(),
            String::new(),
        );
    }

    fn add_device(self: Pin<&mut Self>, handle: i32, only_port: bool) {
        let handle = DeviceHandle(u32::try_from(handle).unwrap_or(u32::MAX));
        // the rule is named after the device it is for, as the session's view lists it
        let rule = self
            .rust()
            .view
            .as_ref()
            .and_then(|view| view.devices.iter().find(|device| device.handle == handle))
            .map_or_else(String::new, |device| device.label().to_owned());
        self.start(
            EditChange::Device { handle, only_port },
            String::new(),
            rule,
        );
    }

    fn set_target(self: Pin<&mut Self>, position: i32, expected: &QString, target: &QString) {
        // only a target Change to offers
        // a target Change to does not offer goes as `match`, which the session refuses as deciding nothing, so the
        // page hears how its edit ended
        let target = keys::target_named(&target.to_string()).unwrap_or(Target::Match);
        let at = usize::try_from(position).unwrap_or(usize::MAX);
        let rule = self.rule_at(at);
        self.start(
            EditChange::Rule(Edit::SetTarget { at, target }),
            expected.to_string(),
            rule,
        );
    }

    fn set_enabled(self: Pin<&mut Self>, position: i32, expected: &QString, enabled: bool) {
        let at = usize::try_from(position).unwrap_or(usize::MAX);
        let rule = self.rule_at(at);
        self.start(
            EditChange::Rule(Edit::SetEnabled { at, enabled }),
            expected.to_string(),
            rule,
        );
    }

    fn remove_rule(self: Pin<&mut Self>, position: i32, expected: &QString) {
        let at = usize::try_from(position).unwrap_or(usize::MAX);
        let rule = self.rule_at(at);
        self.start(
            EditChange::Rule(Edit::Delete { at }),
            expected.to_string(),
            rule,
        );
    }

    fn move_rule(self: Pin<&mut Self>, position: i32, expected: &QString, up: bool) {
        let at = usize::try_from(position).unwrap_or(usize::MAX);
        let rule = self.rule_at(at);
        self.start(
            EditChange::Rule(Edit::moved(at, up)),
            expected.to_string(),
            rule,
        );
    }

    /// Tells the page how its edit ended; the text page takes the text again once its save went through.
    fn finish(mut self: Pin<&mut Self>, action: Action, answer: &Answer, position: Option<usize>) {
        self.as_mut().rust_mut().waiting = None;
        let stored = self.stored_text();
        if self
            .as_mut()
            .rust_mut()
            .editor
            .edited(action, answer.is_done(), &stored)
        {
            self.as_mut().show_text();
            self.as_mut().text_loaded(&QString::from(stored.as_str()));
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
                position,
            } if self.rust().waiting == Some(tag) => {
                self.finish(action, &answer, position);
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
