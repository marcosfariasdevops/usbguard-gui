//! The presets as a `QAbstractListModel` for the Presets page (ADR 0012). The list holds the
//! presets by name and then the files that are not used (damaged), so none is hidden. The library
//! is the session's (#233): every change goes to it and is answered by the
//! [`finished`](ffi::PresetLibrary) signal, and the list follows the presets as the session gives
//! them; this file only converts and forwards. Import and export take the file the page's file
//! dialog chose (through the portal under Flatpak) and hand its path to the session.

use core::pin::Pin;
use std::path::PathBuf;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{
    QByteArray, QHash, QHashPair_i32_QByteArray, QModelIndex, QString, QUrl, QVariant,
};
use usbguard_gui_core::presets::{
    ApplyContext, ApplyHint, Error, ListRow, Preset, Presets, export_file_name,
};
use usbguard_gui_core::text::Message;
use usbguard_gui_core::text::pages::{self, presets as presets_text};
use usbguard_gui_session::{Event, PresetsEvent, PresetsView, Session, StoreState};

use crate::session;
use crate::text as words;
use crate::variant::{flag, int, list, list_of, map};

/// `Qt::UserRole`, where a model's own roles start.
const USER_ROLE: i32 = 0x0100;

/// The role names the QML delegates read, in role order.
const ROLES: [&str; 10] = [
    "presetId",
    "name",
    "ruleCount",
    "unreadableLines",
    "damaged",
    "reason",
    "disabledCount",
    "broadCount",
    "saved",
    "unsaved",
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
        include!("cxx-qt-lib/qurl.h");
        type QUrl = cxx_qt_lib::QUrl;
        include!(<QtCore/QAbstractListModel>);
        type QAbstractListModel;
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        /// The presets of this user: first those that are used, by name, then the files that are not
        /// (`damaged`, with `reason` saying why in words).
        /// `count` is the number of presets that are used. `problem` is empty, or `unreadable` or
        /// `unwritable` when the directory as a whole is not usable (`problemText` says why).
        /// `path` is the directory. `busy` is true while the connected devices are read.
        ///
        /// `store`: the helper keeps the saved presets (ADR 0020), so a file here is a draft; each
        /// row says whether the store has it (`saved`, for a damaged row: a file of the store) and
        /// whether it has a draft (`unsaved`). `unsavedCount` counts the rows with a draft.
        /// `waiting` is true while a change waits for the helper and its password prompt.
        /// `storeProblem` is `loading` while the saved presets are read, `unreadable` when they
        /// could not be (`storeText` says why), else empty; until it is empty nothing is saved or
        /// applied.
        #[qobject]
        #[qml_element]
        #[base = QAbstractListModel]
        #[qproperty(i32, count)]
        #[qproperty(QString, problem)]
        #[qproperty(QString, problem_text)]
        #[qproperty(QString, path)]
        #[qproperty(bool, busy)]
        #[qproperty(bool, store)]
        #[qproperty(i32, unsaved_count)]
        #[qproperty(bool, waiting)]
        #[qproperty(QString, store_problem)]
        #[qproperty(QString, store_text)]
        type PresetLibrary = super::PresetLibraryRust;

        #[cxx_override]
        fn data(self: &PresetLibrary, index: &QModelIndex, role: i32) -> QVariant;

        #[cxx_override]
        fn row_count(self: &PresetLibrary, parent: &QModelIndex) -> i32;

        #[cxx_override]
        fn role_names(self: &PresetLibrary) -> QHash_i32_QByteArray;

        #[inherit]
        unsafe fn begin_reset_model(self: Pin<&mut PresetLibrary>);

        #[inherit]
        unsafe fn end_reset_model(self: Pin<&mut PresetLibrary>);

        /// A change ended. `action` is `create`, `generate`, `rename`, `duplicate`, `remove`,
        /// `import`, `export`, `save`, `saveAll` or `discard`; `key` is empty when it was made, else
        /// `emptyName`, `invalidName`, `nameTaken`, `notFound`, `unwritable`, `unparsed`, `denied`,
        /// `notRunning` or `error`; through the helper also `noHelper`, `unsafeStore`, `damaged`,
        /// `nameDiffers`, `full`, `invalidRules` or `changed` (the saved copy changed while the password
        /// prompt was open); for `import` also `unreadable`, `notRegular`, `tooLarge`, `tooManyRules`,
        /// `notUtf8`, `nul`, `invalidRule` or `preset`. `text` says what happened, empty when a change
        /// has nothing to say. `id` is the preset it made or changed.
        #[qsignal]
        fn finished(
            self: Pin<&mut PresetLibrary>,
            action: &QString,
            id: &QString,
            key: &QString,
            text: &QString,
        );

        /// A preset made from the text of a rule file (empty: no rules).
        #[qinvokable]
        fn create(self: Pin<&mut PresetLibrary>, name: &QString, rules: &QString);

        /// A preset that allows the devices that are allowed now.
        #[qinvokable]
        fn generate(self: Pin<&mut PresetLibrary>, name: &QString);

        #[qinvokable]
        fn rename(self: Pin<&mut PresetLibrary>, id: &QString, name: &QString);

        /// A copy of a preset under another name.
        #[qinvokable]
        fn duplicate(self: Pin<&mut PresetLibrary>, id: &QString, name: &QString);

        /// Makes a preset from the rule file at `file` (a local file URL), named after the file. It
        /// is never applied.
        #[qinvokable]
        fn import_file(self: Pin<&mut PresetLibrary>, file: &QUrl);

        /// Writes the preset `id` to `file` (a local file URL) as `USBGuard` rule text.
        #[qinvokable]
        fn export_preset(self: Pin<&mut PresetLibrary>, id: &QString, file: &QUrl);

        /// The file name to offer when exporting a preset named `name`.
        #[qinvokable]
        fn export_name(self: &PresetLibrary, name: &QString) -> QString;

        /// The broad rules among the enabled ones of the preset `id` as a JS array of
        /// `{rule, kinds, live}` (`BroadRule` in `variant.rs`; kinds: `bare`, `interfaceOnly`, `noId`, `condition`, `unappliable`); `[]` for none.
        #[qinvokable]
        fn broad_rules(self: &PresetLibrary, id: &QString) -> QVariant;

        /// The name of the preset `id`, or empty.
        #[qinvokable]
        fn name_of(self: &PresetLibrary, id: &QString) -> QString;

        /// The row of the preset `id`, or -1.
        #[qinvokable]
        fn row_of(self: &PresetLibrary, id: &QString) -> i32;

        /// Reads the presets again, after a preset file may have changed outside the app.
        #[qinvokable]
        fn reload(self: Pin<&mut PresetLibrary>);

        /// Deletes a preset: a draft here, a saved one through the helper (one password prompt).
        #[qinvokable]
        fn remove_preset(self: Pin<&mut PresetLibrary>, id: &QString);

        /// Reads the saved presets again, after they could not be read.
        #[qinvokable]
        fn retry(self: Pin<&mut PresetLibrary>);

        /// What Save of `id` changes in its saved copy, as a JS object: `{added, removed, moved}`, each
        /// the rules one per line, `{addedCount, removedCount, movedCount}`, and `saved` (false for
        /// a preset never saved, whose rules are all added); `{}` when it has no draft.
        #[qinvokable]
        fn save_review(self: &PresetLibrary, id: &QString) -> QVariant;

        /// What Save All changes, as a JS array of `{name, saved, added, removed, moved}]`, the counts of
        /// each preset with a draft.
        #[qinvokable]
        fn save_all_review(self: &PresetLibrary) -> QVariant;

        /// Save: the draft `id` goes into the store through the helper (one password prompt) and
        /// the draft is removed; `finished` gives the id the store gave it.
        #[qinvokable]
        fn save(self: Pin<&mut PresetLibrary>, id: &QString);

        /// Save All: every draft in turn, one prompt each, until one is refused or dismissed.
        #[qinvokable]
        fn save_all(self: Pin<&mut PresetLibrary>);

        /// Drops the unsaved changes of a saved preset, or a draft never saved.
        #[qinvokable]
        fn discard(self: Pin<&mut PresetLibrary>, id: &QString);

        /// Why a name cannot be used, as `emptyName`, `invalidName` or `nameTaken`, or empty when it
        /// can. `except` is the preset being renamed, which may keep its own name.
        /// Whether Apply works for the preset `id` and why not, as `{enabled, tooltip}`. `state` is the
        /// connection's, `protection` the protection's, `active_id` and `active_status` the active
        /// preset's, `active_busy` whether it is being read or applied.
        #[qinvokable]
        fn apply_offer(
            self: &PresetLibrary,
            id: &QString,
            state: &QString,
            protection: &QString,
            active_busy: bool,
            active_id: &QString,
            active_status: &QString,
        ) -> QVariant;

        /// Whether a preset can be applied now, whichever it is: the connection is up, the protection is not
        /// Paused and the active preset is not busy.
        #[qinvokable]
        fn can_apply(
            self: &PresetLibrary,
            state: &QString,
            protection: &QString,
            active_busy: bool,
        ) -> bool;

        /// Whether an answer's `key` (from `finished` or the active preset's `saved`) is a warning the user can put right
        /// and not an error.
        #[qinvokable]
        fn is_warning(self: &PresetLibrary, key: &QString) -> bool;

        #[qinvokable]
        fn name_problem(self: &PresetLibrary, name: &QString, except: &QString) -> QString;

        /// What to tell beside the name field about `name_problem`: empty for none and for a blank name.
        #[qinvokable]
        fn name_problem_text(self: &PresetLibrary, name: &QString, except: &QString) -> QString;
    }

    impl cxx_qt::Threading for PresetLibrary {}
    impl cxx_qt::Initialize for PresetLibrary {}
}

#[derive(Default)]
pub struct PresetLibraryRust {
    count: i32,
    problem: QString,
    problem_text: QString,
    path: QString,
    busy: bool,
    store: bool,
    unsaved_count: i32,
    waiting: bool,
    store_problem: QString,
    store_text: QString,
    /// The presets as the session last gave them.
    view: Option<PresetsView>,
    rows: Vec<ListRow>,
}

fn index_of(value: usize) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

fn text(value: &str) -> QVariant {
    QVariant::from(&QString::from(value))
}

/// The path of a file URL from the file dialog; another URL as it is, which no file has.
fn path_of(file: &QUrl) -> PathBuf {
    if file.is_local_file() {
        PathBuf::from(file.to_local_file_or_default().to_string())
    } else {
        PathBuf::from(file.to_string())
    }
}

impl ffi::PresetLibrary {
    fn data(&self, index: &QModelIndex, role: i32) -> QVariant {
        let Some(row) = usize::try_from(index.row())
            .ok()
            .and_then(|at| self.rust().rows.get(at))
        else {
            return QVariant::default();
        };
        match role - USER_ROLE {
            0 => text(&row.id),
            1 => text(&row.name),
            2 => QVariant::from(&index_of(row.rule_count)),
            3 => QVariant::from(&index_of(row.unreadable_lines)),
            4 => QVariant::from(&row.damaged()),
            5 => text(&row.damage.as_ref().map_or_else(String::new, |problem| {
                words::show(&Message::damaged_preset(problem, row.saved))
            })),
            6 => QVariant::from(&index_of(row.disabled_count)),
            7 => QVariant::from(&index_of(row.broad_count)),
            8 => QVariant::from(&row.saved),
            9 => QVariant::from(&row.unsaved),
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

    fn presets(&self) -> Option<&Presets> {
        self.rust().view.as_ref().map(|view| &*view.presets)
    }

    /// Shows the presets as the session gave them and why the directory is not usable, if it is not.
    fn show(mut self: Pin<&mut Self>, view: PresetsView) {
        let path = view
            .presets
            .dir()
            .map_or_else(String::new, |p| p.display().to_string());
        let new = view.presets.list();
        // SAFETY: called on this model's own QObject from the Qt thread that runs the callback; the rows are edited only after it and `end_reset_model` follows before any other call on the model, so Qt sees a reset as one bracketed change.
        unsafe { self.as_mut().begin_reset_model() };
        self.as_mut().rust_mut().rows = new;
        // SAFETY: closes the `begin_reset_model` above on the same QObject and thread, after the one edit of the rows.
        unsafe { self.as_mut().end_reset_model() };
        let count = index_of(view.presets.presets().len());
        let (key, problem) = view.presets.problem().map_or_else(
            || (QString::default(), QString::default()),
            |p| {
                (
                    QString::from(p.key()),
                    QString::from(words::show(&Message::directory_problem(p, &path)).as_str()),
                )
            },
        );
        let store_text = match &view.store {
            StoreState::Unreadable(why) => words::show(&Message::StoreUnreadable {
                detail: why.clone(),
            }),
            StoreState::Loading | StoreState::Known => String::new(),
        };
        let unsaved = view.presets.unsaved_count();
        self.as_mut().set_path(QString::from(path.as_str()));
        self.as_mut()
            .set_store_problem(QString::from(view.store.key()));
        self.as_mut()
            .set_store_text(QString::from(store_text.as_str()));
        self.as_mut().set_count(count);
        self.as_mut().set_problem(key);
        self.as_mut().set_store(view.presets.has_store());
        self.as_mut().set_unsaved_count(index_of(unsaved));
        self.as_mut().set_busy(view.generating);
        self.as_mut().set_waiting(view.waiting);
        self.as_mut().set_problem_text(problem);
        self.rust_mut().view = Some(view);
    }

    // why: a Qt invokable has to take self; the session it forwards to is the frontend's one
    #[expect(
        clippy::unused_self,
        reason = "a Qt invokable has to take self; the session it forwards to is the frontend's one"
    )]
    fn create(self: Pin<&mut Self>, name: &QString, rules: &QString) {
        let (name, rules) = (name.to_string(), rules.to_string());
        session::with(|session| session.create_preset(name, rules));
    }

    // why: a Qt invokable has to take self; the session it forwards to is the frontend's one
    #[expect(
        clippy::unused_self,
        reason = "a Qt invokable has to take self; the session it forwards to is the frontend's one"
    )]
    fn generate(self: Pin<&mut Self>, name: &QString) {
        let name = name.to_string();
        session::with(|session| session.generate_preset(name));
    }

    // why: a Qt invokable has to take self; the session it forwards to is the frontend's one
    #[expect(
        clippy::unused_self,
        reason = "a Qt invokable has to take self; the session it forwards to is the frontend's one"
    )]
    fn rename(self: Pin<&mut Self>, id: &QString, name: &QString) {
        let (id, name) = (id.to_string(), name.to_string());
        session::with(|session| session.rename_preset(id, name));
    }

    // why: a Qt invokable has to take self; the session it forwards to is the frontend's one
    #[expect(
        clippy::unused_self,
        reason = "a Qt invokable has to take self; the session it forwards to is the frontend's one"
    )]
    fn duplicate(self: Pin<&mut Self>, id: &QString, name: &QString) {
        let (id, name) = (id.to_string(), name.to_string());
        session::with(|session| session.duplicate_preset(id, name));
    }

    // why: a Qt invokable has to take self; the session it forwards to is the frontend's one
    #[expect(
        clippy::unused_self,
        reason = "a Qt invokable has to take self; the session it forwards to is the frontend's one"
    )]
    fn remove_preset(self: Pin<&mut Self>, id: &QString) {
        let id = id.to_string();
        session::with(|session| session.remove_preset(id));
    }

    // why: a Qt invokable has to take self; the session it forwards to is the frontend's one
    #[expect(
        clippy::unused_self,
        reason = "a Qt invokable has to take self; the session it forwards to is the frontend's one"
    )]
    fn import_file(self: Pin<&mut Self>, file: &QUrl) {
        let path = path_of(file);
        session::with(|session| session.import_preset(path));
    }

    // why: a Qt invokable has to take self; the session it forwards to is the frontend's one
    #[expect(
        clippy::unused_self,
        reason = "a Qt invokable has to take self; the session it forwards to is the frontend's one"
    )]
    fn export_preset(self: Pin<&mut Self>, id: &QString, file: &QUrl) {
        let (id, path) = (id.to_string(), path_of(file));
        session::with(|session| session.export_preset(id, path));
    }

    // why: a Qt invokable has to take self; the session it forwards to is the frontend's one
    #[expect(
        clippy::unused_self,
        reason = "a Qt invokable has to take self; the session it forwards to is the frontend's one"
    )]
    fn save(self: Pin<&mut Self>, id: &QString) {
        let id = id.to_string();
        session::with(|session| session.save_preset(id));
    }

    // why: a Qt invokable has to take self; the session it forwards to is the frontend's one
    #[expect(
        clippy::unused_self,
        reason = "a Qt invokable has to take self; the session it forwards to is the frontend's one"
    )]
    fn save_all(self: Pin<&mut Self>) {
        session::with(Session::save_all_presets);
    }

    // why: a Qt invokable has to take self; the session it forwards to is the frontend's one
    #[expect(
        clippy::unused_self,
        reason = "a Qt invokable has to take self; the session it forwards to is the frontend's one"
    )]
    fn discard(self: Pin<&mut Self>, id: &QString) {
        let id = id.to_string();
        session::with(|session| session.discard_preset(id));
    }

    // why: a Qt invokable has to take self; the session it forwards to is the frontend's one
    #[expect(
        clippy::unused_self,
        reason = "a Qt invokable has to take self; the session it forwards to is the frontend's one"
    )]
    fn reload(self: Pin<&mut Self>) {
        session::with(Session::reload_presets);
    }

    // why: a Qt invokable has to take self; the session it forwards to is the frontend's one
    #[expect(
        clippy::unused_self,
        reason = "a Qt invokable has to take self; the session it forwards to is the frontend's one"
    )]
    fn retry(self: Pin<&mut Self>) {
        session::with(Session::read_saved_presets);
    }

    // why: a QML invokable has to take self, though the name is the same for every list
    #[expect(
        clippy::unused_self,
        reason = "a QML invokable has to take self, though the name is the same for every list"
    )]
    fn export_name(&self, name: &QString) -> QString {
        QString::from(export_file_name(&name.to_string()).as_str())
    }

    fn broad_rules(&self, id: &QString) -> QVariant {
        let broad = self
            .presets()
            .and_then(|presets| presets.get(&id.to_string()))
            .map_or_default(Preset::broad_rules);
        list_of(&broad)
    }

    fn name_of(&self, id: &QString) -> QString {
        self.presets()
            .and_then(|presets| presets.get(&id.to_string()))
            .map_or_else(QString::default, |p| QString::from(p.name()))
    }

    fn row_of(&self, id: &QString) -> i32 {
        self.presets()
            .and_then(|presets| presets.row_of(&id.to_string()))
            .map_or(-1, index_of)
    }

    fn save_review(&self, id: &QString) -> QVariant {
        self.presets()
            .and_then(|presets| presets.save_review(&id.to_string()))
            .map_or_else(
                || map([]),
                |review| {
                    let d = &review.diff;
                    map([
                        ("saved", flag(review.saved)),
                        ("added", text(&d.added.join("\n"))),
                        ("removed", text(&d.removed.join("\n"))),
                        ("moved", text(&d.moved.join("\n"))),
                        ("addedCount", int(d.added.len())),
                        ("removedCount", int(d.removed.len())),
                        ("movedCount", int(d.moved.len())),
                    ])
                },
            )
    }

    fn save_all_review(&self) -> QVariant {
        list(self.presets().map_or_default(|presets| {
            presets
                .save_all_review()
                .iter()
                .map(|review| {
                    map([
                        ("name", text(&review.name)),
                        ("saved", flag(review.saved)),
                        ("added", int(review.diff.added.len())),
                        ("removed", int(review.diff.removed.len())),
                        ("moved", int(review.diff.moved.len())),
                    ])
                })
                .collect::<Vec<_>>()
        }))
    }

    // why: a QML invokable has to take self, though the key is judged the same for every list
    #[expect(
        clippy::unused_self,
        reason = "a QML invokable has to take self, though the key is judged the same for every list"
    )]
    fn is_warning(&self, key: &QString) -> bool {
        Error::key_warns(&key.to_string())
    }

    // why: a QML invokable has to take self, though the facts it judges come with the call
    #[expect(
        clippy::unused_self,
        reason = "a QML invokable has to take self, though the facts it judges come with the call"
    )]
    fn can_apply(&self, state: &QString, protection: &QString, active_busy: bool) -> bool {
        ApplyContext {
            connected: state.to_string() == "connected",
            paused: protection.to_string() == "paused",
            busy: active_busy,
            store_known: true,
            active_id: "",
            active_applied: false,
        }
        .open()
    }

    fn apply_offer(
        &self,
        id: &QString,
        state: &QString,
        protection: &QString,
        active_busy: bool,
        active_id: &QString,
        active_status: &QString,
    ) -> QVariant {
        let (active_id, active_status) = (active_id.to_string(), active_status.to_string());
        let context = ApplyContext {
            connected: state.to_string() == "connected",
            paused: protection.to_string() == "paused",
            busy: active_busy,
            store_known: self
                .rust()
                .view
                .as_ref()
                .is_some_and(|view| view.store == StoreState::Known),
            active_id: &active_id,
            active_applied: active_status == "active",
        };
        let offer = self
            .presets()
            .map_or_default(|presets| presets.apply_offer(&id.to_string(), &context));
        let hint = offer.hint.map_or_else(String::new, |hint| {
            let fixed = match hint {
                ApplyHint::EndPausedFirst => presets_text::Fixed::EndPausedFirst,
                ApplyHint::NotUnderstood => presets_text::Fixed::NotUnderstood,
                ApplyHint::StoreNotRead => presets_text::Fixed::StoreNotRead,
                ApplyHint::SaveFirst => presets_text::Fixed::SaveFirst,
                ApplyHint::AppliesSaved => presets_text::Fixed::AppliesSaved,
            };
            words::show(&Message::Fixed(pages::Fixed::Presets(fixed)))
        });
        map([("enabled", flag(offer.enabled)), ("tooltip", text(&hint))])
    }

    fn name_problem_text(&self, name: &QString, except: &QString) -> QString {
        let except = except.to_string();
        let except = (!except.is_empty()).then_some(except.as_str());
        let text = self
            .presets()
            .and_then(|presets| presets.name_problem(&name.to_string(), except))
            .and_then(Message::name_problem)
            .map_or_else(String::new, |message| words::show(&message));
        QString::from(text.as_str())
    }

    fn name_problem(&self, name: &QString, except: &QString) -> QString {
        let except = except.to_string();
        let except = (!except.is_empty()).then_some(except.as_str());
        let key = self
            .presets()
            .and_then(|presets| presets.name_problem(&name.to_string(), except))
            .map_or("", |p| Error::Name(p).key());
        QString::from(key)
    }

    /// Runs on the GUI thread: takes in one event of the session's.
    fn hear(self: Pin<&mut Self>, event: PresetsEvent) {
        match event {
            PresetsEvent::Library(view) => self.show(view),
            PresetsEvent::Done { action, id, answer } => {
                let text = answer
                    .message
                    .as_ref()
                    .map_or_else(String::new, words::show);
                self.finished(
                    &QString::from(action.key()),
                    &QString::from(id.as_str()),
                    &QString::from(answer.key),
                    &QString::from(text.as_str()),
                );
            }
            _ => {}
        }
    }
}

impl cxx_qt::Initialize for ffi::PresetLibrary {
    fn initialize(self: Pin<&mut Self>) {
        let object = self.qt_thread();
        session::listen(move |event| {
            if let Event::Presets(event @ (PresetsEvent::Library(_) | PresetsEvent::Done { .. })) =
                event
            {
                let event = event.clone();
                // why: a failed queue means the object is gone, and nobody is left to tell
                object.queue(move |object| object.hear(event)).ok();
            }
        });
    }
}
