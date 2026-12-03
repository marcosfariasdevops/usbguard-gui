//! The presets as a `QAbstractListModel` for the Presets page, from `usbguard_gui_core::presets`
//! (ADR 0012). The list holds the presets by name and then the files that are not used (damaged), so
//! none is hidden. Each change is saved at once and answered by [`finished`](ffi::PresetLibrary)
//! signal; this file only converts and forwards. With the helper's store (ADR 0020) the files are
//! drafts: Save, a rename or a delete of a saved preset goes through the helper on a thread of its
//! own, since it waits at a password prompt (`crate::saved`). Import and export take the file the page's file
//! dialog chose (through the portal under Flatpak) and go to `presets::transfer`; an import only
//! makes a preset, it never applies one. Generating from the connected devices reads the
//! daemon on a thread of its own, the way the first-run assistant does, and never writes to it.

use core::pin::Pin;
use std::path::PathBuf;
use std::thread;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{
    QByteArray, QHash, QHashPair_i32_QByteArray, QModelIndex, QString, QUrl, QVariant,
};
use usbguard_gui_core::daemon::Error as DaemonError;
use usbguard_gui_core::daemon::{Device, SystemBus};
use usbguard_gui_core::first_run::{self, Failure};
use usbguard_gui_core::presets::{self, Error, ImportError, Preset, Presets, export_file_name};

use crate::saved;
use usbguard_gui_core::rule::broad_json;
use usbguard_gui_core::store::{File, State};
use usbguard_gui_core::text::Message;

use crate::text as words;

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

        /// The broad rules among the enabled ones of the preset `id` as JSON, `[{rule, kinds}]`
        /// (kinds: `bare`, `interfaceOnly`, `noId`, `condition`, `unappliable`); `[]` for none.
        #[qinvokable]
        fn broad_rules(self: &PresetLibrary, id: &QString) -> QString;

        /// The name of the preset `id`, or empty.
        #[qinvokable]
        fn name_of(self: &PresetLibrary, id: &QString) -> QString;

        /// The row of the preset `id`, or -1.
        #[qinvokable]
        fn row_of(self: &PresetLibrary, id: &QString) -> i32;

        /// Reads the presets again, after a preset file was changed elsewhere in the app.
        #[qinvokable]
        fn reload(self: Pin<&mut PresetLibrary>);

        /// Deletes a preset: a draft here, a saved one through the helper (one password prompt).
        #[qinvokable]
        fn remove_preset(self: Pin<&mut PresetLibrary>, id: &QString);

        /// The saved presets were read (again): the other views read the presets again.
        #[qsignal]
        fn saved_read(self: Pin<&mut PresetLibrary>);

        /// Reads the saved presets again, after they could not be read.
        #[qinvokable]
        fn retry(self: Pin<&mut PresetLibrary>);

        /// What Save of `id` changes in its saved copy, as JSON: `{added, removed, moved}`, each
        /// the rules one per line, `{addedCount, removedCount, movedCount}`, and `saved` (false for
        /// a preset never saved, whose rules are all added); `{}` when it has no draft.
        #[qinvokable]
        fn save_review(self: &PresetLibrary, id: &QString) -> QString;

        /// What Save All changes, as JSON: `[{name, saved, added, removed, moved}]`, the counts of
        /// each preset with a draft.
        #[qinvokable]
        fn save_all_review(self: &PresetLibrary) -> QString;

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
        #[qinvokable]
        fn name_problem(self: &PresetLibrary, name: &QString, except: &QString) -> QString;

        /// What to tell beside the name field about `name_problem`: empty for none and for a blank name.
        #[qinvokable]
        fn name_problem_text(self: &PresetLibrary, name: &QString, except: &QString) -> QString;
    }

    impl cxx_qt::Threading for PresetLibrary {}
    impl cxx_qt::Initialize for PresetLibrary {}
}

/// One line of the list.
struct Row {
    id: String,
    name: String,
    rule_count: i32,
    unreadable_lines: i32,
    disabled_count: i32,
    broad_count: i32,
    damaged: bool,
    /// Why a damaged file is not used, in words; empty for a preset that is.
    reason: String,
    saved: bool,
    unsaved: bool,
}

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
    presets: Presets,
    /// The state file, where an import marks its preset "not reviewed" and a delete drops it.
    state: File<State>,
    rows: Vec<Row>,
}

impl Default for PresetLibraryRust {
    fn default() -> Self {
        let presets = saved::open();
        Self {
            count: 0,
            problem: QString::default(),
            problem_text: QString::default(),
            store: false,
            unsaved_count: 0,
            waiting: false,
            store_problem: QString::default(),
            store_text: QString::default(),
            path: QString::from(
                presets
                    .dir()
                    .map_or_default(|p| p.display().to_string())
                    .as_str(),
            ),
            busy: false,
            presets,
            state: File::open(crate::session::dirs().state()),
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

/// The local path of a file URL from the file dialog; `None` for any other URL.
fn local(file: &QUrl) -> Option<PathBuf> {
    file.is_local_file()
        .then(|| PathBuf::from(file.to_local_file_or_default().to_string()))
}

fn rows(presets: &Presets) -> Vec<Row> {
    let used = presets.presets().iter().map(|p| Row {
        id: p.id().to_owned(),
        name: p.name().to_owned(),
        rule_count: index_of(p.rule_count()),
        unreadable_lines: index_of(p.unparsed_count()),
        disabled_count: index_of(p.disabled_count()),
        broad_count: index_of(p.broad_rules().len()),
        damaged: false,
        reason: String::new(),
        saved: presets.is_saved(p.id()),
        unsaved: presets.unsaved(p.id()),
    });
    let damaged = presets.damaged().iter().map(|d| Row {
        id: d.id.clone(),
        name: d.path.display().to_string(),
        rule_count: 0,
        unreadable_lines: 0,
        disabled_count: 0,
        broad_count: 0,
        damaged: true,
        reason: words::show(&Message::damaged_preset(&d.problem, d.saved)),
        saved: d.saved,
        unsaved: false,
    });
    used.chain(damaged).collect()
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
            2 => QVariant::from(&row.rule_count),
            3 => QVariant::from(&row.unreadable_lines),
            4 => QVariant::from(&row.damaged),
            5 => text(&row.reason),
            6 => QVariant::from(&row.disabled_count),
            7 => QVariant::from(&row.broad_count),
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

    /// Shows the presets as they are now and why the directory is not usable, if it is not.
    fn show(mut self: Pin<&mut Self>) {
        // SAFETY: called on this model's own QObject from the Qt thread that runs the callback; the rows are edited only after it and `end_reset_model` follows before any other call on the model, so Qt sees a reset as one bracketed change.
        unsafe { self.as_mut().begin_reset_model() };
        let new = rows(&self.rust().presets);
        self.as_mut().rust_mut().rows = new;
        // SAFETY: closes the `begin_reset_model` above on the same QObject and thread, after the one edit of the rows.
        unsafe { self.as_mut().end_reset_model() };
        let count = index_of(self.rust().presets.presets().len());
        let (key, text) = self.rust().presets.problem().map_or_else(
            || (QString::default(), QString::default()),
            |p| {
                let path = self.path().to_string();
                (
                    QString::from(p.key()),
                    QString::from(words::show(&Message::directory_problem(p, &path)).as_str()),
                )
            },
        );
        let store = self.rust().presets.has_store();
        let unsaved = self.rust().rows.iter().filter(|r| r.unsaved).count();
        let (store_key, store_why) = saved::problem();
        let store_text = if store_key == "unreadable" {
            words::show(&Message::StoreUnreadable { detail: store_why })
        } else {
            String::new()
        };
        self.as_mut().set_store_problem(QString::from(store_key));
        self.as_mut()
            .set_store_text(QString::from(store_text.as_str()));
        self.as_mut().set_count(count);
        self.as_mut().set_problem(key);
        self.as_mut().set_store(store);
        self.as_mut().set_unsaved_count(index_of(unsaved));
        self.set_problem_text(text);
    }

    /// Tells the page how a change through the helper ended, after reading the presets again. `saved` is how many
    /// presets a Save All saved.
    fn helper_done(
        mut self: Pin<&mut Self>,
        action: &str,
        id: &str,
        saved: Result<usize, DaemonError>,
    ) {
        self.as_mut().set_waiting(false);
        self.as_mut().rust_mut().presets = saved::open();
        let (id, key, message) = match saved {
            Ok(count) => {
                let preset = || self.name_of(&QString::from(id)).to_string();
                let message = match action {
                    "save" => Some(Message::PresetSaved { preset: preset() }),
                    "saveAll" => Some(Message::PresetsSaved { count }),
                    _ => None,
                };
                (id.to_owned(), "", message)
            }
            Err(error) => {
                let key = saved::failure(&error);
                log::warn!("presets: {action}: {key}");
                (String::new(), key, Some(Message::helper_failure(&error)))
            }
        };
        self.announce(action, &id, key, message.as_ref());
    }

    /// Shows the presets as they are now and tells the page how a change ended; `message` is what to say, if
    /// anything.
    fn announce(
        mut self: Pin<&mut Self>,
        action: &str,
        id: &str,
        key: &str,
        message: Option<&Message>,
    ) {
        self.as_mut().show();
        let text = message.map_or_else(String::new, words::show);
        self.finished(
            &QString::from(action),
            &QString::from(id),
            &QString::from(key),
            &QString::from(text.as_str()),
        );
    }

    /// Runs `job` (a change through the helper, which may wait at a password prompt) on a thread
    /// of its own, reads the saved presets again there, and hands what it returned to `then` on
    /// the GUI thread.
    fn through_helper<T: Send + 'static>(
        mut self: Pin<&mut Self>,
        job: impl FnOnce() -> T + Send + 'static,
        then: impl FnOnce(Pin<&mut Self>, T) + Send + 'static,
    ) {
        if *self.waiting() {
            return;
        }
        self.as_mut().set_waiting(true);
        let gui = self.qt_thread();
        let started = thread::Builder::new()
            .name("usbguard-presets-helper".to_owned())
            .spawn(move || {
                let answer = job();
                saved::refresh();
                // why: a failed queue means the object is gone, and nobody is left to tell
                gui.queue(move |object| then(object, answer)).ok();
            });
        if let Err(error) = started {
            log::error!("cannot start the presets thread: {error}");
            self.set_waiting(false);
        }
    }

    /// Reads the saved presets on a thread of its own, then shows them and tells the other views.
    fn read_store(self: Pin<&mut Self>) {
        let gui = self.qt_thread();
        let started = thread::Builder::new()
            .name("usbguard-presets-read".to_owned())
            .spawn(move || {
                saved::refresh();
                // why: a failed queue means the object is gone, and nobody is left to tell
                gui.queue(|mut object| {
                    object.as_mut().rust_mut().presets = saved::open();
                    object.as_mut().show();
                    object.saved_read();
                })
                .ok();
            });
        if let Err(error) = started {
            log::error!("cannot start the presets thread: {error}");
        }
    }

    fn retry(self: Pin<&mut Self>) {
        self.read_store();
    }

    fn save_review(&self, id: &QString) -> QString {
        let review = self.rust().presets.save_diff(&id.to_string());
        let json = review.map_or_else(
            || serde_json::json!({}),
            |d| {
                serde_json::json!({
                    "saved": self.rust().presets.is_saved(&id.to_string()),
                    "added": d.added.join("\n"),
                    "removed": d.removed.join("\n"),
                    "moved": d.moved.join("\n"),
                    "addedCount": d.added.len(),
                    "removedCount": d.removed.len(),
                    "movedCount": d.moved.len(),
                })
            },
        );
        QString::from(json.to_string().as_str())
    }

    fn save_all_review(&self) -> QString {
        let presets = &self.rust().presets;
        let all: Vec<serde_json::Value> = presets
            .presets()
            .iter()
            .filter_map(|p| {
                let d = presets.save_diff(p.id())?;
                Some(serde_json::json!({
                    "name": p.name(),
                    "saved": presets.is_saved(p.id()),
                    "added": d.added.len(),
                    "removed": d.removed.len(),
                    "moved": d.moved.len(),
                }))
            })
            .collect();
        QString::from(serde_json::Value::from(all).to_string().as_str())
    }

    /// The draft `old` is in the store as `new`: the draft goes unless it was edited while the
    /// prompt was open (then it stays, as changes to `new`), and the active preset and the "not
    /// reviewed" mark follow a changed id.
    fn took_in(mut self: Pin<&mut Self>, old: &str, new: &str, sent: &str) {
        let rust = self.as_mut().rust_mut();
        let rust = rust.get_mut();
        match rust.presets.discard_if(old, new, sent) {
            Ok(true) => {}
            Ok(false) => log::info!("presets: edited while saving; the newer edits stay a draft"),
            Err(error) => log::warn!("presets: the saved draft stays: {}", error.key()),
        }
        crate::helper::saved(old, new);
        if old != new
            && let Err(problem) = rust.state.update(|state| state.moved(old, new))
        {
            log::warn!(
                "state file: the preset's new id is not noted: {}",
                problem.key()
            );
        }
    }

    fn save(self: Pin<&mut Self>, id: &QString) {
        let id = id.to_string();
        if !saved::problem().0.is_empty() {
            return;
        }
        let Some((sent, name, text)) = self.rust().presets.save_request(&id) else {
            self.done("save", Err(Error::NotFound));
            return;
        };
        self.through_helper(
            move || {
                let result = saved::save(&sent, &name, &text);
                (id, text, result)
            },
            |mut object, (old, text, result)| {
                if let Ok(new) = &result {
                    object.as_mut().took_in(&old, new, &text);
                }
                let new = result.as_ref().map_or_else(|_| String::new(), Clone::clone);
                object.helper_done("save", &new, result.map(|_| 0));
            },
        );
    }

    fn save_all(self: Pin<&mut Self>) {
        if !saved::problem().0.is_empty() {
            return;
        }
        let requests: Vec<(String, (String, String, String))> = self
            .rust()
            .presets
            .presets()
            .iter()
            .filter_map(|p| Some((p.id().to_owned(), self.rust().presets.save_request(p.id())?)))
            .collect();
        if requests.is_empty() {
            self.done("saveAll", Err(Error::NotFound));
            return;
        }
        self.through_helper(
            move || {
                let mut taken = Vec::new();
                for (old, (sent, name, text)) in requests {
                    match saved::save(&sent, &name, &text) {
                        Ok(new) => taken.push((old, new, text)),
                        Err(error) => return (taken, Err(error)),
                    }
                }
                (taken, Ok(()))
            },
            |mut object, (taken, result)| {
                for (old, new, text) in &taken {
                    object.as_mut().took_in(old, new, text);
                }
                let result = result.map(|()| taken.len());
                object.helper_done("saveAll", "", result);
            },
        );
    }

    fn discard(mut self: Pin<&mut Self>, id: &QString) {
        let id = id.to_string();
        let result = self.as_mut().rust_mut().presets.discard(&id).map(|()| id);
        self.done("discard", result);
    }

    /// Tells the page how an action ended and shows the list again.
    fn done(self: Pin<&mut Self>, action: &str, result: Result<String, Error>) {
        let (id, key, message) = match result {
            Ok(id) => {
                let name = self.name_of(&QString::from(id.as_str())).to_string();
                let message = match action {
                    "export" => Some(Message::Exported { preset: name }),
                    "generate" => Some(Message::Generated { preset: name }),
                    _ => None,
                };
                (id, "", message)
            }
            Err(error) => {
                log::warn!("presets: {action}: {}", error.key());
                (
                    String::new(),
                    error.key(),
                    Some(Message::library_error(&error)),
                )
            }
        };
        self.announce(action, &id, key, message.as_ref());
    }

    fn create(mut self: Pin<&mut Self>, name: &QString, rules: &QString) {
        let result = self
            .as_mut()
            .rust_mut()
            .presets
            .create(&name.to_string(), &rules.to_string());
        self.done("create", result);
    }

    fn rename(mut self: Pin<&mut Self>, id: &QString, name: &QString) {
        let id = id.to_string();
        if self.rust().presets.is_saved(&id) {
            let name = name.to_string().trim().to_owned();
            if let Some(problem) = self.rust().presets.name_problem(&name, Some(&id)) {
                self.done("rename", Err(Error::Name(problem)));
                return;
            }
            self.through_helper(
                move || (id.clone(), saved::rename(&id, &name)),
                |object, (id, result)| {
                    object.helper_done("rename", &id, result.map(|()| 0));
                },
            );
            return;
        }
        let result = self
            .as_mut()
            .rust_mut()
            .presets
            .rename(&id, &name.to_string())
            .map(|()| id);
        self.done("rename", result);
    }

    fn duplicate(mut self: Pin<&mut Self>, id: &QString, name: &QString) {
        let result = self
            .as_mut()
            .rust_mut()
            .presets
            .duplicate(&id.to_string(), &name.to_string());
        self.done("duplicate", result);
    }

    fn remove_preset(mut self: Pin<&mut Self>, id: &QString) {
        let id = id.to_string();
        let presets = &self.rust().presets;
        if presets.is_saved(&id) || presets.damaged().iter().any(|d| d.saved && d.id == id) {
            self.through_helper(
                move || (id.clone(), saved::delete(&id)),
                |mut object, (id, result)| {
                    if result.is_ok() {
                        drop_draft(object.as_mut().rust_mut().get_mut(), &id);
                    }
                    object.helper_done("remove", &id, result.map(|()| 0));
                },
            );
            return;
        }
        let rust = self.as_mut().rust_mut();
        let rust = rust.get_mut();
        let result = rust
            .presets
            .delete_unmarking(&id, &mut rust.state)
            .map(|dropped| {
                if let Some(problem) = dropped {
                    log::warn!("state file: the mark is not dropped: {}", problem.key());
                }
                id
            });
        self.done("remove", result);
    }

    fn import_file(mut self: Pin<&mut Self>, file: &QUrl) {
        // the file may have been made by another copy of the app meanwhile: import into what is on disk
        self.as_mut().rust_mut().presets = saved::open();
        let result = match local(file) {
            Some(path) => {
                let rust = self.as_mut().rust_mut();
                let rust = rust.get_mut();
                rust.presets
                    .import_marked(&path, &mut rust.state)
                    .map(|(id, marked)| {
                        if let Some(problem) = marked {
                            log::warn!("state file: not marked not reviewed: {}", problem.key());
                        }
                        id
                    })
            }
            None => Err(ImportError::Unreadable(file.to_string())),
        };
        let (id, key, message) = match result {
            Ok(id) => {
                let preset = self.name_of(&QString::from(id.as_str())).to_string();
                (id, "", Message::Imported { preset })
            }
            Err(error) => {
                log::warn!("presets: import: {}", error.key());
                (String::new(), error.key(), Message::import_error(&error))
            }
        };
        self.announce("import", &id, key, Some(&message));
    }

    fn export_preset(mut self: Pin<&mut Self>, id: &QString, file: &QUrl) {
        let id = id.to_string();
        let result = match local(file) {
            Some(path) => self.rust().presets.export(&id, &path).map(|()| id),
            None => Err(Error::Unwritable(file.to_string())),
        };
        self.as_mut().done("export", result);
    }

    // why: a QML invokable has to take self, though the name is the same for every list
    #[expect(
        clippy::unused_self,
        reason = "a QML invokable has to take self, though the name is the same for every list"
    )]
    fn export_name(&self, name: &QString) -> QString {
        QString::from(export_file_name(&name.to_string()).as_str())
    }

    fn broad_rules(&self, id: &QString) -> QString {
        let broad = self
            .rust()
            .presets
            .get(&id.to_string())
            .map_or_default(Preset::broad_rules);
        QString::from(broad_json(&broad).as_str())
    }

    fn name_of(&self, id: &QString) -> QString {
        self.rust()
            .presets
            .get(&id.to_string())
            .map_or_else(QString::default, |p| QString::from(p.name()))
    }

    fn row_of(&self, id: &QString) -> i32 {
        let id = id.to_string();
        self.rust()
            .rows
            .iter()
            .position(|row| !row.damaged && row.id == id)
            .map_or(-1, index_of)
    }

    fn reload(mut self: Pin<&mut Self>) {
        self.as_mut().rust_mut().presets = saved::open();
        self.as_mut().show();
        if saved::needs_read() {
            self.read_store();
        }
    }

    fn name_problem_text(&self, name: &QString, except: &QString) -> QString {
        let except = except.to_string();
        let except = (!except.is_empty()).then_some(except.as_str());
        let text = self
            .rust()
            .presets
            .name_problem(&name.to_string(), except)
            .and_then(Message::name_problem)
            .map_or_else(String::new, |message| words::show(&message));
        QString::from(text.as_str())
    }

    fn name_problem(&self, name: &QString, except: &QString) -> QString {
        let except = except.to_string();
        let except = (!except.is_empty()).then_some(except.as_str());
        let key = self
            .rust()
            .presets
            .name_problem(&name.to_string(), except)
            .map_or("", |p| Error::Name(p).key());
        QString::from(key)
    }

    fn generate(mut self: Pin<&mut Self>, name: &QString) {
        if *self.busy() {
            return;
        }
        let name = name.to_string();
        if let Some(problem) = self.rust().presets.name_problem(&name, None) {
            self.done("generate", Err(Error::Name(problem)));
            return;
        }
        self.as_mut().set_busy(true);
        let gui = self.qt_thread();
        let started = thread::Builder::new()
            .name("usbguard-presets-generate".to_owned())
            .spawn(move || {
                let result: Result<Vec<Device>, Failure> = futures_executor::block_on(async {
                    let bus = SystemBus::new();
                    let daemon = first_run::open(&bus).await?;
                    Ok(presets::from_connected(&daemon).await?)
                });
                // why: a failed queue means the object is gone, and nobody is left to tell
                gui.queue(move |object| object.got_devices(&name, result))
                    .ok();
            });
        if let Err(error) = started {
            log::error!("cannot start the presets thread: {error}");
            self.set_busy(false);
        }
    }

    /// Runs on the GUI thread, queued by the generate job.
    fn got_devices(mut self: Pin<&mut Self>, name: &str, result: Result<Vec<Device>, Failure>) {
        self.as_mut().set_busy(false);
        match result {
            Ok(devices) => {
                log::info!("presets: generating from {} devices", devices.len());
                let made = self
                    .as_mut()
                    .rust_mut()
                    .presets
                    .create_from_devices(name, &devices);
                self.done("generate", made);
            }
            Err(failure) => {
                log::warn!("presets: generating failed: {}", failure.key());
                self.announce(
                    "generate",
                    "",
                    failure.key(),
                    Some(&Message::devices_failure(&failure)),
                );
            }
        }
    }
}

impl cxx_qt::Initialize for ffi::PresetLibrary {
    fn initialize(mut self: Pin<&mut Self>) {
        self.as_mut().show();
        if saved::needs_read() {
            self.read_store();
        }
    }
}

/// A removed preset's draft, if it has one, and its unreviewed mark go with it.
fn drop_draft(rust: &mut PresetLibraryRust, id: &str) {
    if let Err(error) = rust.presets.discard(id)
        && error != Error::NotFound
    {
        log::warn!("presets: the draft stays: {}", error.key());
    }
    if let Err(problem) = rust.state.update(|s| s.drop_unreviewed(id)) {
        log::warn!("state file: the mark is not dropped: {}", problem.key());
    }
}
