//! The presets as a `QAbstractListModel` for the Presets page, from `usbguard_gui_core::presets`
//! (ADR 0012). The list holds the presets by name and then the files that are not used (damaged), so
//! none is hidden. Each change is saved at once and answered by [`finished`](ffi::PresetLibrary)
//! signal; this file only converts and forwards. Import and export take the file the page's file
//! dialog chose (through the portal under Flatpak) and go to `presets::transfer`; an import only
//! makes a preset, it never applies one. Generating from the connected devices reads the
//! daemon on a thread of its own, the way the first-run assistant does, and never writes to it.

// why: clippy flags the boxed Rust struct in the code cxx-qt generates for the QObject, which is not ours to change
#![allow(clippy::unnecessary_box_returns)]

use core::pin::Pin;
use std::path::PathBuf;
use std::thread;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{
    QByteArray, QHash, QHashPair_i32_QByteArray, QModelIndex, QString, QUrl, QVariant,
};
use usbguard_gui_core::daemon::{Device, SystemBus};
use usbguard_gui_core::first_run::{self, Failure};
use usbguard_gui_core::presets::{
    self, Error, ImportError, Preset, Presets, export_file_name, presets_dir,
};
use usbguard_gui_core::rule::broad_json;
use usbguard_gui_core::store::{File, State, state_path};

/// `Qt::UserRole`, where a model's own roles start.
const USER_ROLE: i32 = 0x0100;

/// The role names the QML delegates read, in role order.
const ROLES: [&str; 9] = [
    "presetId",
    "name",
    "ruleCount",
    "unreadableLines",
    "damaged",
    "problem",
    "detail",
    "disabledCount",
    "broadCount",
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
        /// (`damaged`, with `problem` as `unreadable` or `newer` and the system's words in `detail`).
        /// `count` is the number of presets that are used. `problem` is empty, or `unreadable` or
        /// `unwritable` when the directory as a whole is not usable (`problemDetail` says why).
        /// `path` is the directory. `busy` is true while the connected devices are read.
        #[qobject]
        #[qml_element]
        #[base = QAbstractListModel]
        #[qproperty(i32, count)]
        #[qproperty(QString, problem)]
        #[qproperty(QString, problem_detail)]
        #[qproperty(QString, path)]
        #[qproperty(bool, busy)]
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
        /// `import` or `export`; `key` is empty when it was made, else `emptyName`, `invalidName`,
        /// `nameTaken`, `notFound`, `unwritable`, `unparsed` (`detail`: how many lines), `denied`,
        /// `notRunning` or `error` (`detail` has the system's words); for `import` also
        /// `unreadable`, `notRegular`, `tooLarge`, `tooManyRules`, `notUtf8`, `nul`, `invalidRule`
        /// (`detail`: the parser's words with the line, column and token) or `preset`. `id` is the
        /// preset it made or changed.
        #[qsignal]
        fn finished(
            self: Pin<&mut PresetLibrary>,
            action: &QString,
            id: &QString,
            key: &QString,
            detail: &QString,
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

        #[qinvokable]
        fn remove_preset(self: Pin<&mut PresetLibrary>, id: &QString);

        /// Why a name cannot be used, as `emptyName`, `invalidName` or `nameTaken`, or empty when it
        /// can. `except` is the preset being renamed, which may keep its own name.
        #[qinvokable]
        fn name_problem(self: &PresetLibrary, name: &QString, except: &QString) -> QString;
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
    problem: &'static str,
    detail: String,
}

pub struct PresetLibraryRust {
    count: i32,
    problem: QString,
    problem_detail: QString,
    path: QString,
    busy: bool,
    presets: Presets,
    /// The state file, where an import marks its preset "not reviewed" and a delete drops it.
    state: File<State>,
    rows: Vec<Row>,
}

impl Default for PresetLibraryRust {
    fn default() -> Self {
        let presets = Presets::open(presets_dir());
        Self {
            count: 0,
            problem: QString::default(),
            problem_detail: QString::default(),
            path: QString::from(
                presets
                    .dir()
                    .map_or_default(|p| p.display().to_string())
                    .as_str(),
            ),
            busy: false,
            presets,
            state: File::open(state_path()),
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
        problem: "",
        detail: String::new(),
    });
    let damaged = presets.damaged().iter().map(|d| Row {
        id: d.id.clone(),
        name: d.path.display().to_string(),
        rule_count: 0,
        unreadable_lines: 0,
        disabled_count: 0,
        broad_count: 0,
        damaged: true,
        problem: d.problem.key(),
        detail: d.problem.detail(),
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
            5 => text(row.problem),
            6 => text(&row.detail),
            7 => QVariant::from(&row.disabled_count),
            8 => QVariant::from(&row.broad_count),
            _ => QVariant::default(),
        }
    }

    fn row_count(&self, _parent: &QModelIndex) -> i32 {
        index_of(self.rust().rows.len())
    }

    // why: a Qt override has to take self, the roles are the same for every model
    #[allow(clippy::unused_self)]
    fn role_names(&self) -> QHash<QHashPair_i32_QByteArray> {
        let mut names = QHash::<QHashPair_i32_QByteArray>::default();
        for (at, name) in (USER_ROLE..).zip(ROLES) {
            names.insert(at, QByteArray::from(name));
        }
        names
    }

    /// Shows the presets as they are now and why the directory is not usable, if it is not.
    fn show(mut self: Pin<&mut Self>) {
        // why: the begin and end calls bracket the one edit of the rows between them, as Qt requires
        unsafe { self.as_mut().begin_reset_model() };
        let new = rows(&self.rust().presets);
        self.as_mut().rust_mut().rows = new;
        unsafe { self.as_mut().end_reset_model() };
        let count = index_of(self.rust().presets.presets().len());
        let (key, detail) = self.rust().presets.problem().map_or_else(
            || (QString::default(), QString::default()),
            |p| (QString::from(p.key()), QString::from(p.detail().as_str())),
        );
        self.as_mut().set_count(count);
        self.as_mut().set_problem(key);
        self.set_problem_detail(detail);
    }

    /// Tells the page how an action ended and shows the list again.
    fn done(mut self: Pin<&mut Self>, action: &str, result: Result<String, Error>) {
        let (id, key, detail) = match result {
            Ok(id) => (id, "", String::new()),
            Err(error) => {
                log::warn!("presets: {action}: {}", error.key());
                (String::new(), error.key(), error.detail())
            }
        };
        self.as_mut().show();
        self.finished(
            &QString::from(action),
            &QString::from(id.as_str()),
            &QString::from(key),
            &QString::from(detail.as_str()),
        );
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
        self.as_mut().rust_mut().presets = Presets::open(presets_dir());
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
        let (id, key, detail) = match result {
            Ok(id) => (id, "", String::new()),
            Err(error) => {
                log::warn!("presets: import: {}", error.key());
                (String::new(), error.key(), error.detail())
            }
        };
        self.as_mut().show();
        self.finished(
            &QString::from("import"),
            &QString::from(id.as_str()),
            &QString::from(key),
            &QString::from(detail.as_str()),
        );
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
    #[allow(clippy::unused_self)]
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
        self.as_mut().rust_mut().presets = Presets::open(presets_dir());
        self.show();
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
                self.as_mut().show();
                self.finished(
                    &QString::from("generate"),
                    &QString::default(),
                    &QString::from(failure.key()),
                    &QString::from(failure.detail().as_str()),
                );
            }
        }
    }
}

impl cxx_qt::Initialize for ffi::PresetLibrary {
    fn initialize(self: Pin<&mut Self>) {
        self.show();
    }
}
