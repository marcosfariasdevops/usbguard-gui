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
    QByteArray, QHash, QHashPair_i32_QByteArray, QList, QModelIndex, QString, QUrl, QVariant,
};
use usbguard_gui_core::active::Status;
use usbguard_gui_core::presets::{
    ApplyContext, ApplyOffer, Error, ListRow, Preset, Presets, export_file_name,
};
use usbguard_gui_core::protection::Protection;
use usbguard_gui_core::text::Message;
use usbguard_gui_session::{Event, PresetsEvent, PresetsView, Session, StoreState};

use crate::session;
use crate::text as words;
use crate::variant::{flag, int, list, list_of, map};

/// `Qt::UserRole`, where a model's own roles start.
const USER_ROLE: i32 = 0x0100;

/// The role names the QML delegates read, in role order.
const ROLES: [&str; 12] = [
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
    "applyEnabled",
    "applyTooltip",
];

/// The roles that depend on [`ApplyFacts`]: what Apply of a row does and says.
const APPLY_ROLES: [i32; 2] = [USER_ROLE + 10, USER_ROLE + 11];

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
        #[qproperty(bool, can_apply)]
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

        /// What the rest of the window knows that decides whether Apply works: whether it is `connected`,
        /// the key of the `protection`, whether the active preset is `busy` (being read or applied) and the
        /// id and the status key of the active preset. Each row's `applyEnabled` and `applyTooltip` follow
        /// from them and the library's own state; `canApply` says whether any preset can be applied now.
        #[qinvokable]
        fn set_apply_facts(
            self: Pin<&mut PresetLibrary>,
            connected: bool,
            protection: &QString,
            busy: bool,
            active_id: &QString,
            active_status: &QString,
        );

        /// Whether an answer's `key` (from `finished` or the active preset's `saved`) is a warning the user can put right
        /// and not an error.
        #[qinvokable]
        fn is_warning(self: &PresetLibrary, key: &QString) -> bool;

        /// Why a name cannot be used, as `emptyName`, `invalidName` or `nameTaken`, or empty when it
        /// can. `except` is the preset being renamed, which may keep its own name.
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
// why: each bool is a QML property the bridge declares, one field apiece
#[expect(
    clippy::struct_excessive_bools,
    reason = "each bool is a QML property the bridge declares, one field apiece"
)]
pub struct PresetLibraryRust {
    count: i32,
    problem: QString,
    problem_text: QString,
    path: QString,
    busy: bool,
    store: bool,
    unsaved_count: i32,
    waiting: bool,
    can_apply: bool,
    store_problem: QString,
    store_text: QString,
    /// What the window last said of the connection and the active preset.
    facts: ApplyFacts,
    /// The presets as the session last gave them.
    view: Option<PresetsView>,
    rows: Vec<ListRow>,
}

/// What the window knows that decides whether a preset can be applied, as `set_apply_facts` took it.
struct ApplyFacts {
    connected: bool,
    protection: Option<Protection>,
    busy: bool,
    active_id: String,
    active_status: Status,
}

impl Default for ApplyFacts {
    fn default() -> Self {
        Self {
            connected: false,
            protection: None,
            busy: false,
            active_id: String::new(),
            active_status: Status::Unknown,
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
            10 => QVariant::from(&self.offer(&row.id).enabled),
            11 => text(&self.offer_tooltip(&row.id)),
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
        let (store_key, has_store) = (view.store.key(), view.presets.has_store());
        let (generating, waiting) = (view.generating, view.waiting);
        // the view first: what a delegate asks of it (`applyOffer`) is read when the reset makes it again
        self.as_mut().rust_mut().view = Some(view);
        // SAFETY: called on this model's own QObject from the Qt thread that runs the callback; the rows are edited only after it and `end_reset_model` follows before any other call on the model, so Qt sees a reset as one bracketed change.
        unsafe { self.as_mut().begin_reset_model() };
        self.as_mut().rust_mut().rows = new;
        // SAFETY: closes the `begin_reset_model` above on the same QObject and thread, after the one edit of the rows.
        unsafe { self.as_mut().end_reset_model() };
        self.as_mut().set_path(QString::from(path.as_str()));
        self.as_mut().set_store_problem(QString::from(store_key));
        self.as_mut()
            .set_store_text(QString::from(store_text.as_str()));
        self.as_mut().set_count(count);
        self.as_mut().set_problem(key);
        self.as_mut().set_store(has_store);
        self.as_mut().set_unsaved_count(index_of(unsaved));
        self.as_mut().set_busy(generating);
        self.as_mut().set_waiting(waiting);
        self.set_problem_text(problem);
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

    /// What Apply of the preset `id` does now, from the window's facts and the library's own state.
    fn offer(&self, id: &str) -> ApplyOffer {
        let facts = &self.rust().facts;
        let context = ApplyContext {
            connected: facts.connected,
            protection: facts.protection,
            busy: facts.busy,
            store_known: self
                .rust()
                .view
                .as_ref()
                .is_some_and(|view| view.store == StoreState::Known),
            active_id: &facts.active_id,
            active_status: facts.active_status,
        };
        self.presets()
            .map_or_default(|presets| presets.apply_offer(id, &context))
    }

    fn offer_tooltip(&self, id: &str) -> String {
        self.offer(id)
            .hint
            .map_or_else(String::new, |hint| words::show(&Message::apply_hint(hint)))
    }

    fn set_apply_facts(
        mut self: Pin<&mut Self>,
        connected: bool,
        protection: &QString,
        busy: bool,
        active_id: &QString,
        active_status: &QString,
    ) {
        let facts = ApplyFacts {
            connected,
            protection: Protection::from_key(&protection.to_string()),
            busy,
            active_id: active_id.to_string(),
            active_status: Status::from_key(&active_status.to_string()).unwrap_or(Status::Unknown),
        };
        let open = ApplyContext::open(connected, facts.protection, busy);
        self.as_mut().rust_mut().facts = facts;
        self.as_mut().set_can_apply(open);
        let rows = index_of(self.rust().rows.len());
        if rows > 0 {
            let no_parent = QModelIndex::default();
            let (first, last) = (
                self.index(0, 0, &no_parent),
                self.index(rows - 1, 0, &no_parent),
            );
            let mut roles = QList::<i32>::default();
            for role in APPLY_ROLES {
                roles.append(role);
            }
            self.as_mut().data_changed(&first, &last, &roles);
        }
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
