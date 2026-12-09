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
use usbguard_gui_core::presets::{ListRow, NameDialog, Presets, export_file_name};
use usbguard_gui_core::text::Message;
use usbguard_gui_session::{Event, PresetsEvent, PresetsView, Session, StoreState};

use crate::keys;
use crate::session;
use crate::text as words;
use crate::variant::{changed_span, flag, int, list, list_of, map};

/// `Qt::UserRole`, where a model's own roles start.
const USER_ROLE: i32 = 0x0100;

/// The role names the QML delegates read, in role order.
const ROLES: [&str; 14] = [
    "presetId",
    "name",
    "canExport",
    "exportTooltip",
    "damaged",
    "saved",
    "unsaved",
    "isActive",
    "notReviewed",
    "warns",
    "summary",
    "applyEnabled",
    "applyTooltip",
    "canDiscard",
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
        include!("cxx-qt-lib/qlist.h");
        type QList_i32 = cxx_qt_lib::QList<i32>;
        include!(<QtCore/QAbstractListModel>);
        type QAbstractListModel;
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        /// The presets of this user: first those that are used, by name, then the files that are not
        /// (`damaged`, with `reason` saying why in words).
        /// `count` is the number of presets that are used. `problem` is empty, or `unreadable` or
        /// `unwritable` when the directory as a whole is not usable (`problemText` says why).
        /// `path` is the directory. `busyText` says the one thing the page waits for (the connected devices being
        /// read, a change, a review or an apply under way, the saved presets being read), as the session picks it
        /// (`PresetsView::busy`); empty when it waits for nothing.
        ///
        /// `store`: the helper keeps the saved presets (ADR 0020), so a file here is a draft; each
        /// row says whether the store has it (`saved`, for a damaged row: a file of the store) and
        /// whether it has a draft (`unsaved`). `unsavedCount` counts the rows with a draft.
        /// `storeProblem` is `loading` while the saved presets are read, `unreadable` when they
        /// could not be (`storeText` says why), else empty; until it is empty nothing is saved or
        /// applied.
        ///
        /// What the page offers and says now is the session's, and comes with the presets: `canGenerate`
        /// (a preset from the connected devices), `canRename`, `canDelete`, `canSave` (Save and Save All), `canApply` (the window
        /// lets a preset be applied; each row's `applyEnabled` and `applyTooltip` say what Apply of it
        /// does), `unprotected` (the notice that no store keeps
        /// the presets), `modified` (the notice that the rules moved away from the active preset
        /// `modifiedId`, `modifiedName`, with `canSaveInto`), `offerSave` (the notice that offers to save
        /// the rules as a preset) and `importedBroad`, the broad rules of the preset just imported as a JS
        /// array of `{rule, kinds, live}` (`BroadRule` in `variant.rs`), `[]` after the next action. Each
        /// row says whether it `isActive`, is `notReviewed` and `warns`, its `summary`, whether its unsaved changes
        /// can be discarded (`canDiscard`) and whether it `canExport`, with what to tell beside Export
        /// (`exportTooltip`).
        #[qobject]
        #[qml_element]
        #[base = QAbstractListModel]
        #[qproperty(i32, count)]
        #[qproperty(QString, problem)]
        #[qproperty(QString, problem_text)]
        #[qproperty(QString, path)]
        #[qproperty(QString, busy_text)]
        #[qproperty(bool, store)]
        #[qproperty(i32, unsaved_count)]
        #[qproperty(bool, can_generate)]
        #[qproperty(bool, can_rename)]
        #[qproperty(bool, can_delete)]
        #[qproperty(bool, can_save)]
        #[qproperty(bool, names_known)]
        #[qproperty(bool, can_apply)]
        #[qproperty(bool, unprotected)]
        #[qproperty(bool, modified)]
        #[qproperty(QString, modified_id)]
        #[qproperty(QString, modified_name)]
        #[qproperty(bool, can_save_into)]
        #[qproperty(bool, offer_save)]
        #[qproperty(QVariant, imported_broad)]
        #[qproperty(QString, store_problem)]
        #[qproperty(QString, store_text)]
        type PresetLibrary = super::PresetLibraryRust;

        #[cxx_override]
        fn data(self: &PresetLibrary, index: &QModelIndex, role: i32) -> QVariant;

        #[inherit]
        fn index(self: &PresetLibrary, row: i32, column: i32, parent: &QModelIndex) -> QModelIndex;

        #[inherit]
        #[qsignal]
        fn data_changed(
            self: Pin<&mut PresetLibrary>,
            top_left: &QModelIndex,
            bottom_right: &QModelIndex,
            roles: &QList_i32,
        );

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
        /// has nothing to say. `id` is the preset it made or changed. `tone` says how to show it, as the shared code names how grave it is: `information`, `positive`, `warning` or `error`.
        #[qsignal]
        fn finished(
            self: Pin<&mut PresetLibrary>,
            action: &QString,
            id: &QString,
            key: &QString,
            text: &QString,
            tone: &QString,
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

        /// The name of the preset `id`, or empty.
        #[qinvokable]
        fn name_of(self: &PresetLibrary, id: &QString) -> QString;

        /// The row of the preset `id`, or -1.
        #[qinvokable]
        fn row_of(self: &PresetLibrary, id: &QString) -> i32;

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

        /// What the name dialog for `mode` (`new`, `generate`, `rename`, `duplicate` or `saveLive`) says, as core
        /// offers it: `{title, button, explained, defaultName, takesRules}`; `id` and `name` are the preset renamed
        /// or duplicated. `explained` is empty for none.
        #[qinvokable]
        fn name_dialog(
            self: &PresetLibrary,
            mode: &QString,
            id: &QString,
            name: &QString,
        ) -> QVariant;

        /// Whether `typed` can be the name the dialog for `mode` asks, and what to tell beside the name field if it
        /// cannot (empty for none and for a blank name): `{usable, problem}`.
        #[qinvokable]
        fn check_name(
            self: &PresetLibrary,
            mode: &QString,
            id: &QString,
            typed: &QString,
        ) -> QVariant;

        /// The name as it is kept: the blanks around `typed` do not count.
        #[qinvokable]
        fn trimmed_name(self: &PresetLibrary, typed: &QString) -> QString;
    }

    impl cxx_qt::Threading for PresetLibrary {}
    impl cxx_qt::Initialize for PresetLibrary {}
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "each bool is a QML property the bridge declares, one field apiece"
)]
pub struct PresetLibraryRust {
    count: i32,
    problem: QString,
    problem_text: QString,
    path: QString,
    busy_text: QString,
    store: bool,
    unsaved_count: i32,
    can_generate: bool,
    can_rename: bool,
    can_delete: bool,
    can_save: bool,
    /// Whether the session has said what presets there are, which a name is checked against.
    names_known: bool,
    can_apply: bool,
    unprotected: bool,
    modified: bool,
    modified_id: QString,
    modified_name: QString,
    can_save_into: bool,
    offer_save: bool,
    imported_broad: QVariant,
    store_problem: QString,
    store_text: QString,
    /// The presets as the session last gave them.
    view: Option<PresetsView>,
    rows: Vec<ListRow>,
}

impl Default for PresetLibraryRust {
    fn default() -> Self {
        Self {
            count: 0,
            problem: QString::default(),
            problem_text: QString::default(),
            path: QString::default(),
            busy_text: QString::default(),
            store: false,
            unsaved_count: 0,
            can_generate: false,
            can_rename: false,
            can_delete: false,
            can_save: false,
            names_known: false,
            can_apply: false,
            unprotected: false,
            modified: false,
            modified_id: QString::default(),
            modified_name: QString::default(),
            can_save_into: false,
            offer_save: false,
            imported_broad: list(std::iter::empty()),
            store_problem: QString::default(),
            store_text: QString::default(),
            view: None,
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
            2 => QVariant::from(&row.can_export),
            3 => text(&words::show(&Message::export_hint(row))),
            4 => QVariant::from(&row.damaged()),
            5 => QVariant::from(&row.saved),
            6 => QVariant::from(&row.unsaved),
            7 => QVariant::from(&row.active),
            8 => QVariant::from(&row.not_reviewed),
            9 => QVariant::from(&row.warns()),
            10 => text(&words::show(&Message::preset_row(row))),
            11 => QVariant::from(&row.apply.enabled),
            12 => text(
                &row.apply
                    .hint
                    .map_or_else(String::new, |hint| words::show(&Message::apply_hint(hint))),
            ),
            13 => QVariant::from(&row.can_discard),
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

    /// Shows the presets as the session gave them, with what the page offers and says of them, and why the
    /// directory is not usable, if it is not.
    fn show(mut self: Pin<&mut Self>, view: PresetsView) {
        let path = view
            .presets
            .dir()
            .map_or_else(String::new, |p| p.display().to_string());
        let new = view.rows.clone();
        let count = index_of(view.presets.presets().len());
        let (key, problem) = view.presets.problem().map_or_else(
            || (QString::default(), QString::default()),
            |p| {
                (
                    QString::from(keys::store_problem(p)),
                    QString::from(words::show(&Message::directory_problem(p, &path)).as_str()),
                )
            },
        );
        let store_text = match &view.store {
            StoreState::Unreadable(_) => words::show(&Message::store_unreadable()),
            StoreState::Loading | StoreState::Known => String::new(),
        };
        let unsaved = view.presets.unsaved_count();
        let (store_key, has_store) = (keys::store_state(&view.store), view.presets.has_store());
        let busy = view.busy.map_or_else(String::new, |busy| {
            words::show(&Message::presets_busy(busy))
        });
        // the rows first, so a binding that reads a flag of the page finds the rows it goes with
        self.as_mut().show_rows(new);
        self.as_mut().show_offers(&view);
        self.as_mut().rust_mut().view = Some(view);
        self.as_mut().set_names_known(true);
        self.as_mut().set_path(QString::from(path.as_str()));
        self.as_mut().set_store_problem(QString::from(store_key));
        self.as_mut()
            .set_store_text(QString::from(store_text.as_str()));
        self.as_mut().set_count(count);
        self.as_mut().set_problem(key);
        self.as_mut().set_store(has_store);
        self.as_mut().set_unsaved_count(index_of(unsaved));
        self.as_mut().set_busy_text(QString::from(busy.as_str()));
        self.set_problem_text(problem);
    }

    /// What the page offers and says now, as the session's view has it.
    fn show_offers(mut self: Pin<&mut Self>, view: &PresetsView) {
        self.as_mut().set_can_generate(view.can_generate);
        self.as_mut().set_can_rename(view.can_rename);
        self.as_mut().set_can_delete(view.can_delete);
        self.as_mut().set_can_save(view.can_save);
        self.as_mut().set_can_apply(view.can_apply);
        self.as_mut().set_unprotected(view.unprotected);
        let (id, name, can_save_into) = view.modified.as_ref().map_or_default(|notice| {
            (
                notice.id.as_str(),
                notice.name.as_str(),
                notice.can_save_into,
            )
        });
        self.as_mut().set_modified_id(QString::from(id));
        self.as_mut().set_modified_name(QString::from(name));
        self.as_mut().set_can_save_into(can_save_into);
        self.as_mut().set_modified(view.modified.is_some());
        self.as_mut().set_offer_save(view.offer_save);
        self.set_imported_broad(list_of(&view.imported_broad));
    }

    /// Puts `new` in place of the rows. The same presets in the same order, as when only what they are
    /// shown against changed, are told as changed rows, so the list keeps its place and its open menu;
    /// anything else is a reset.
    fn show_rows(mut self: Pin<&mut Self>, new: Vec<ListRow>) {
        let same = {
            let old = &self.rust().rows;
            old.len() == new.len() && old.iter().zip(&new).all(|(old, new)| old.id == new.id)
        };
        if same {
            if self.rust().rows == new {
                return;
            }
            self.as_mut().rust_mut().rows = new;
            let roles: Vec<i32> = (USER_ROLE..).take(ROLES.len()).collect();
            if let Some((first, last, roles)) = changed_span(self.rust().rows.len(), &roles) {
                let no_parent = QModelIndex::default();
                let (first, last) = (
                    self.index(first, 0, &no_parent),
                    self.index(last, 0, &no_parent),
                );
                self.as_mut().data_changed(&first, &last, &roles);
            }
            return;
        }
        // SAFETY: called on this model's own QObject from the Qt thread that runs the callback; the rows are edited only after it and `end_reset_model` follows before any other call on the model, so Qt sees a reset as one bracketed change.
        unsafe { self.as_mut().begin_reset_model() };
        self.as_mut().rust_mut().rows = new;
        // SAFETY: closes the `begin_reset_model` above on the same QObject and thread, after the one edit of the rows.
        unsafe { self.as_mut().end_reset_model() };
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

    // why: a Qt invokable has to take self; the dialog is core's and needs no state
    #[expect(
        clippy::unused_self,
        reason = "a Qt invokable has to take self; the dialog is core's and needs no state"
    )]
    fn name_dialog(&self, mode: &QString, id: &QString, name: &QString) -> QVariant {
        let Some(dialog) = Self::asked_name(mode, id, &name.to_string()) else {
            return QVariant::default();
        };
        map([
            ("title", text(&words::show(&dialog.title))),
            ("button", text(&words::show(&dialog.button))),
            (
                "explained",
                text(
                    &dialog
                        .explained
                        .as_ref()
                        .map_or_else(String::new, words::show),
                ),
            ),
            ("defaultName", text(&dialog.default_name)),
            ("takesRules", flag(dialog.takes_rules)),
        ])
    }

    fn check_name(&self, mode: &QString, id: &QString, typed: &QString) -> QVariant {
        // no mode yet, while the page has no dialog open: nothing to check, and nothing wrong
        let checked = keys::name_mode_named(&mode.to_string()).map(|mode| {
            NameDialog::check_for(mode, &id.to_string(), self.presets(), &typed.to_string())
        });
        map([
            (
                "usable",
                flag(checked.as_ref().is_some_and(|check| check.usable)),
            ),
            (
                "problem",
                text(
                    &checked
                        .and_then(|check| check.problem)
                        .map_or_else(String::new, |message| words::show(&message)),
                ),
            ),
        ])
    }

    // why: a Qt invokable has to take self; what is kept of a name is core's and needs no state
    #[expect(
        clippy::unused_self,
        reason = "a Qt invokable has to take self; what is kept of a name is core's and needs no state"
    )]
    fn trimmed_name(&self, typed: &QString) -> QString {
        QString::from(NameDialog::trimmed(&typed.to_string()))
    }

    /// The name dialog the page asks for by its `mode`; none, and a line in the log, for a mode there is none of.
    fn asked_name(mode: &QString, id: &QString, name: &str) -> Option<NameDialog> {
        let mode = keys::name_mode_named(&mode.to_string());
        if mode.is_none() {
            // why: the QML only asks for the five modes, so this is a mismatch between the page and the bridge
            log::error!("the Presets page asked for a name dialog there is none of");
        }
        mode.map(|mode| NameDialog::of(mode, &id.to_string(), name))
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
                    &QString::from(keys::preset_action(action)),
                    &QString::from(id.as_str()),
                    &QString::from(keys::answer(&answer, "")),
                    &QString::from(text.as_str()),
                    &QString::from(keys::tone(answer.tone)),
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
