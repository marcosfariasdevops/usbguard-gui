//! The rule editor (#24) as a `QAbstractListModel`: one preset's rules, in the order `USBGuard`
//! decides in, and the edits the Presets page makes to them, one rule at a time or as the whole
//! rule text (the Edit as Text page). Everything it decides is `usbguard_gui_core::editor`; this
//! file converts and forwards.
//!
//! An edit first reads the connected devices and the default for unknown devices on a thread of its
//! own, for the lock-out guard, the way an apply does; it is then made and saved on the GUI thread.
//! When `USBGuard` cannot be reached the edit is saved without the guard: a preset is only a file,
//! and applying it runs the guard again.

use crate::text as words;
use core::pin::Pin;
use std::thread;
use usbguard_gui_core::text::Message;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{QByteArray, QHash, QHashPair_i32_QByteArray, QModelIndex, QString, QVariant};
use usbguard_gui_core::connection::Connector;
use usbguard_gui_core::daemon::{DeviceHandle, SystemBus};
use usbguard_gui_core::devices::UsbIds;
use usbguard_gui_core::editor::{
    Edit, EditError, Request, Surroundings, apply_edit, parse_one, parse_text, rows,
    rule_for_device,
};
use usbguard_gui_core::first_run;
use usbguard_gui_core::ports::PortId;
use usbguard_gui_core::ports::templates::{self, Applied, Kind};
use usbguard_gui_core::presets::{Preset, Presets};
use usbguard_gui_core::rule::Target;
use usbguard_gui_core::rules_view::Row;

use crate::saved;

/// `Qt::UserRole`, where a model's own roles start.
const USER_ROLE: i32 = 0x0100;

/// The role names the QML delegates read, in role order.
const ROLES: [&str; 16] = [
    "ruleText",
    "rawText",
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
    "label",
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
        /// the lines the parser does not understand, which are kept and not listed. `busy` is true
        /// while an edit reads the connected devices. `textProblem` and `textProblemText` are
        /// what `checkText` found, as `edited`'s keys and the words for them; empty when the text can be
        /// saved. For `invalidRule`, `textProblemLine` and `textProblemColumn` are where (from
        /// 1, the column in characters), else 0.
        #[qobject]
        #[qml_element]
        #[base = QAbstractListModel]
        #[qproperty(QString, preset_id)]
        #[qproperty(QString, preset_name)]
        #[qproperty(bool, found)]
        #[qproperty(i32, count)]
        #[qproperty(i32, unreadable_lines)]
        #[qproperty(bool, busy)]
        #[qproperty(QString, text_problem)]
        #[qproperty(QString, text_problem_text)]
        #[qproperty(i32, text_problem_line)]
        #[qproperty(i32, text_problem_column)]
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

        /// An edit ended. `action` is `add`, `target`, `enabled`, `delete`, `moveUp`, `moveDown`,
        /// `text` or `portTemplate`; `key` is empty when it was saved, else `lockout` (`names`: the input devices that would stop
        /// working, one per line; send it again confirmed), `notFound`, `changed`, `atEdge`,
        /// `empty`, `notOneRule`, `invalidRule`, `nul`, `notDeciding`,
        /// `gone`, `tooLarge`, `tooManyRules` or `unwritable` (`text` says why,
        /// in a sentence, empty for a lock-out).
        /// `position` is the rule's place after the edit, -1 for none.
        #[qsignal]
        fn edited(
            self: Pin<&mut PresetRules>,
            action: &QString,
            key: &QString,
            names: &QString,
            position: i32,
            text: &QString,
        );

        /// Lists the rules of this preset, read again from its file.
        #[qinvokable]
        fn open(self: Pin<&mut PresetRules>, id: &QString);

        /// Reads the preset again, after it was changed elsewhere in the app.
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

        /// Writes a rule template for the port `portId`, whose kernel names are `viaPorts`
        /// (comma-separated), at the top of the preset, in place of the port's old one (#21).
        /// `choice` is `block`, `devices` (the connected devices `handles`, comma-separated),
        /// `kind:<key>` (`usbguard_gui_core::ports::templates::Kind::key`), `regenerate` (the
        /// port's template with its names now) or `remove`. Ends with `edited("portTemplate", …)`.
        #[qinvokable]
        fn port_template(
            self: Pin<&mut PresetRules>,
            port_id: &QString,
            via_ports: &QString,
            choice: &QString,
            handles: &QString,
            confirmed: bool,
        );

        /// The template the port has in the preset, as JSON `{template, kind, kindName, devices, stale}`
        /// (`usbguard_gui_core::ports::templates::Applied`, with the kind's name in words), or "" for none.
        #[qinvokable]
        fn port_template_of(self: &PresetRules, port_id: &QString, via_ports: &QString) -> QString;

        /// The kinds a port template can keep a port for, as JSON `[{key, name}]` in the order to offer them.
        #[qinvokable]
        fn port_kinds(self: &PresetRules) -> QString;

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
}

/// An edit waiting for the connected devices.
enum Pending {
    Edit(Edit),
    Device {
        handle: DeviceHandle,
        only_port: bool,
    },
    PortTemplate {
        id: PortId,
        via: Vec<String>,
        choice: String,
        handles: Vec<DeviceHandle>,
    },
}

fn split(list: &QString) -> Vec<String> {
    list.to_string()
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

pub struct PresetRulesRust {
    preset_id: QString,
    preset_name: QString,
    found: bool,
    count: i32,
    unreadable_lines: i32,
    busy: bool,
    text_problem: QString,
    text_problem_text: QString,
    text_problem_line: i32,
    text_problem_column: i32,
    presets: Presets,
    ids: &'static UsbIds,
    /// Each rule with whether it is disabled.
    rows: Vec<(Row, bool)>,
}

impl Default for PresetRulesRust {
    fn default() -> Self {
        Self {
            preset_id: QString::default(),
            preset_name: QString::default(),
            found: false,
            count: 0,
            unreadable_lines: 0,
            busy: false,
            text_problem: QString::default(),
            text_problem_text: QString::default(),
            text_problem_line: 0,
            text_problem_column: 0,
            presets: saved::open(),
            ids: UsbIds::shared(),
            rows: Vec::new(),
        }
    }
}

fn index_of(value: usize) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

fn text(value: &str) -> QVariant {
    QVariant::from(&QString::from(value))
}

const fn action_of(edit: &Edit) -> &'static str {
    match edit {
        Edit::Add(_) => "add",
        Edit::SetTarget { .. } => "target",
        Edit::Delete { .. } => "delete",
        Edit::SetEnabled { .. } => "enabled",
        Edit::MoveUp { .. } => "moveUp",
        Edit::MoveDown { .. } => "moveDown",
        Edit::Text(_) => "text",
    }
}

fn applied_json(applied: &Applied) -> String {
    serde_json::json!({
        "template": applied.template,
        "kind": applied.kind.map_or("", Kind::key),
        "kindName": applied.kind.map_or_else(String::new, |kind| words::show(&Message::PortKind(kind))),
        "devices": applied.devices,
        "stale": applied.stale,
    })
    .to_string()
}

/// Where the rule is once `edit` is made in a preset of `count` rules (before the edit).
fn position_after(edit: &Edit, count: usize) -> i32 {
    match edit {
        Edit::Add(_) => index_of(count),
        Edit::SetTarget { at, .. } | Edit::SetEnabled { at, .. } => index_of(*at),
        Edit::Delete { .. } | Edit::Text(_) => -1,
        Edit::MoveUp { at } => index_of(at.saturating_sub(1)),
        Edit::MoveDown { at } => index_of(at + 1),
    }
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
            12 => text(row.label()),
            13 => QVariant::from(disabled),
            14 => text(&words::show(&Message::rule_target(row.target))),
            15 => text(&Message::reach_text(row.reach)),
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

    /// Shows the preset's rules as they are now.
    fn show(mut self: Pin<&mut Self>) {
        let id = self.preset_id().to_string();
        let (rows, name, unreadable, found) = match self.rust().presets.get(&id) {
            Some(preset) => (
                rows(preset.document(), self.rust().ids),
                preset.name().to_owned(),
                preset.unparsed_count(),
                true,
            ),
            None => (Vec::new(), String::new(), 0, false),
        };
        let count = index_of(rows.len());
        // SAFETY: called on this model's own QObject from the Qt thread that runs the callback; the rows are edited only after it and `end_reset_model` follows before any other call on the model, so Qt sees a reset as one bracketed change.
        unsafe { self.as_mut().begin_reset_model() };
        self.as_mut().rust_mut().rows = rows;
        // SAFETY: closes the `begin_reset_model` above on the same QObject and thread, after the one edit of the rows.
        unsafe { self.as_mut().end_reset_model() };
        self.as_mut().set_preset_name(QString::from(name.as_str()));
        self.as_mut().set_found(found);
        self.as_mut().set_count(count);
        self.set_unreadable_lines(index_of(unreadable));
    }

    fn open(mut self: Pin<&mut Self>, id: &QString) {
        self.as_mut().set_preset_id(id.clone());
        self.reload();
    }

    fn reload(mut self: Pin<&mut Self>) {
        self.as_mut().rust_mut().presets = saved::open();
        self.show();
    }

    // why: a QML invokable has to take self, though the check is the same for every list
    #[expect(
        clippy::unused_self,
        reason = "a QML invokable has to take self, though the check is the same for every list"
    )]
    fn rule_problem(&self, text: &QString) -> QString {
        QString::from(parse_one(&text.to_string()).err().map_or("", |e| e.key()))
    }

    // why: as above
    #[expect(clippy::unused_self, reason = "as above")]
    fn rule_problem_text(&self, text: &QString) -> QString {
        let said = parse_one(&text.to_string())
            .err()
            .and_then(|error| Message::edit_error(&error, false))
            .map_or_else(String::new, |message| words::show(&message));
        QString::from(said.as_str())
    }

    fn text(&self) -> QString {
        let id = self.preset_id().to_string();
        self.rust()
            .presets
            .get(&id)
            .map_or_else(QString::default, |p| QString::from(p.text().as_str()))
    }

    fn check_text(mut self: Pin<&mut Self>, text: &QString) {
        let error = parse_text(&text.to_string()).err();
        let (key, said) = error.as_ref().map_or_else(Default::default, |e| {
            let message = Message::edit_error(e, true);
            (
                e.key(),
                message.map_or_else(String::new, |m| words::show(&m)),
            )
        });
        let (line, column) = match &error {
            Some(EditError::Invalid(at)) => (index_of(at.line), index_of(at.column)),
            _ => (0, 0),
        };
        self.as_mut().set_text_problem(QString::from(key));
        self.as_mut()
            .set_text_problem_text(QString::from(said.as_str()));
        self.as_mut().set_text_problem_line(line);
        self.set_text_problem_column(column);
    }

    fn save_text(self: Pin<&mut Self>, text: &QString, expected: &QString, confirmed: bool) {
        match parse_text(&text.to_string()) {
            Ok(document) => self.start(
                Pending::Edit(Edit::Text(document)),
                expected.to_string(),
                confirmed,
            ),
            Err(error) => self.finish("text", -1, &Err(error)),
        }
    }

    fn add_rule(self: Pin<&mut Self>, text: &QString, confirmed: bool) {
        match parse_one(&text.to_string()) {
            Ok(rule) => self.start(Pending::Edit(Edit::Add(rule)), String::new(), confirmed),
            Err(error) => self.finish("add", -1, &Err(error)),
        }
    }

    fn port_template(
        self: Pin<&mut Self>,
        port_id: &QString,
        via_ports: &QString,
        choice: &QString,
        handles: &QString,
        confirmed: bool,
    ) {
        let expected = self.text().to_string();
        let handles = split(handles)
            .iter()
            .filter_map(|h| h.parse().ok().map(DeviceHandle))
            .collect();
        self.start(
            Pending::PortTemplate {
                id: PortId::from_string(port_id.to_string()),
                via: split(via_ports),
                choice: choice.to_string(),
                handles,
            },
            expected,
            confirmed,
        );
    }

    // why: the kinds are a fixed list of core, the same for every preset
    #[expect(
        clippy::unused_self,
        reason = "the kinds are a fixed list of core, the same for every preset"
    )]
    fn port_kinds(&self) -> QString {
        let kinds: Vec<serde_json::Value> = Kind::ALL
            .into_iter()
            .map(|kind| serde_json::json!({"key": kind.key(), "name": words::show(&Message::PortKind(kind))}))
            .collect();
        QString::from(serde_json::Value::from(kinds).to_string().as_str())
    }

    fn port_template_of(&self, port_id: &QString, via_ports: &QString) -> QString {
        let id = PortId::from_string(port_id.to_string());
        let found = self
            .rust()
            .presets
            .get(&self.preset_id().to_string())
            .and_then(|p| templates::applied(p.document(), &id, &split(via_ports)));
        QString::from(
            found
                .map_or_else(String::new, |a| applied_json(&a))
                .as_str(),
        )
    }

    fn add_device(self: Pin<&mut Self>, handle: i32, only_port: bool, confirmed: bool) {
        let handle = DeviceHandle(u32::try_from(handle).unwrap_or(u32::MAX));
        self.start(
            Pending::Device { handle, only_port },
            String::new(),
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
        let target = Target::from_keyword(&target.to_string()).unwrap_or(Target::Match);
        self.start(
            Pending::Edit(Edit::SetTarget { at, target }),
            expected.to_string(),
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
        self.start(
            Pending::Edit(Edit::SetEnabled { at, enabled }),
            expected.to_string(),
            confirmed,
        );
    }

    fn remove_rule(self: Pin<&mut Self>, position: i32, expected: &QString, confirmed: bool) {
        let at = usize::try_from(position).unwrap_or(usize::MAX);
        self.start(
            Pending::Edit(Edit::Delete { at }),
            expected.to_string(),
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
        let edit = if up {
            Edit::MoveUp { at }
        } else {
            Edit::MoveDown { at }
        };
        self.start(Pending::Edit(edit), expected.to_string(), confirmed);
    }

    /// Reads the connected devices on a thread of its own, then makes the edit.
    fn start(mut self: Pin<&mut Self>, pending: Pending, expected: String, confirmed: bool) {
        if *self.busy() {
            return;
        }
        self.as_mut().set_busy(true);
        let gui = self.qt_thread();
        let started = thread::Builder::new()
            .name("usbguard-rule-edit".to_owned())
            .spawn(move || {
                let around = futures_executor::block_on(async {
                    let bus = SystemBus::new();
                    let daemon = first_run::open(&bus).await.ok()?;
                    Surroundings::read(&daemon, bus.other_inputs()).await.ok()
                });
                // why: a failed queue means the object is gone, and nobody is left to tell
                gui.queue(move |object| {
                    object.got_surroundings(pending, &expected, confirmed, around);
                })
                .ok();
            });
        if let Err(error) = started {
            log::error!("cannot start the rule edit thread: {error}");
            self.set_busy(false);
        }
    }

    /// Runs on the GUI thread, queued by [`Self::start`].
    fn got_surroundings(
        mut self: Pin<&mut Self>,
        pending: Pending,
        expected: &str,
        confirmed: bool,
        around: Option<Surroundings>,
    ) {
        self.as_mut().set_busy(false);
        if around.is_none() {
            log::warn!(
                "rule editor: the connected devices cannot be read; saving without the lock-out guard"
            );
        }
        let around = around.unwrap_or_default();
        let templating = matches!(pending, Pending::PortTemplate { .. });
        // the file may have changed since the list was made: edit what is on disk
        self.as_mut().rust_mut().presets = saved::open();
        let edit = match pending {
            Pending::Edit(edit) => edit,
            Pending::PortTemplate {
                id,
                via,
                choice,
                handles,
            } => {
                let preset = self.preset_id().to_string();
                let Some(document) = self.rust().presets.get(&preset).map(Preset::document) else {
                    return self.finish("portTemplate", -1, &Err(EditError::NotFound));
                };
                match templates::edited(document, (&id, &via, &choice, &handles), &around.devices) {
                    Ok(document) => Edit::Text(document),
                    Err(error) => return self.finish("portTemplate", -1, &Err(error)),
                }
            }
            Pending::Device { handle, only_port } => {
                match rule_for_device(&around.devices, handle, only_port) {
                    Ok(rule) => Edit::Add(rule),
                    Err(error) => return self.finish("add", -1, &Err(error)),
                }
            }
        };
        let request = Request {
            preset: self.preset_id().to_string(),
            edit,
            expected: expected.to_owned(),
            confirmed,
        };
        let count = self
            .rust()
            .presets
            .get(&request.preset)
            .map_or(0, Preset::entry_count);
        let result = apply_edit(&mut self.as_mut().rust_mut().presets, &request, &around);
        let action = if templating {
            "portTemplate"
        } else {
            action_of(&request.edit)
        };
        self.finish(action, position_after(&request.edit, count), &result);
    }

    fn finish(
        mut self: Pin<&mut Self>,
        action: &str,
        position: i32,
        result: &Result<(), EditError>,
    ) {
        let (key, text, names, position) = match result {
            Ok(()) => (String::new(), String::new(), String::new(), position),
            Err(error) => {
                log::warn!("rule editor: {action}: {}", error.key());
                let names = match error {
                    EditError::Lockout { names, .. } => names.join("\n"),
                    _ => String::new(),
                };
                let text = Message::edit_error(error, action == "text")
                    .map_or_else(String::new, |message| words::show(&message));
                (error.key().to_owned(), text, names, -1)
            }
        };
        self.as_mut().show();
        self.edited(
            &QString::from(action),
            &QString::from(key.as_str()),
            &QString::from(names.as_str()),
            position,
            &QString::from(text.as_str()),
        );
    }
}
