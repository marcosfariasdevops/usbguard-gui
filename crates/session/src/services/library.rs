//! The preset library (ADR 0012, ADR 0020 to 0022): this user's preset files and, with the
//! Helper, its store of saved presets, of which the files are drafts. The services thread keeps one
//! [`Presets`] that the active preset and the rule editor use too, and what is known of the store:
//! never read on the services thread, it is read by a job at start, after every change made
//! through the Helper, and on a retry. A read that failed is not kept as the answer: the next
//! reload asks again. A change through the Helper waits at a password prompt, so it runs as a job,
//! one at a time.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use usbguard_gui_core::active::Failure;
use usbguard_gui_core::daemon::Error as DaemonError;
use usbguard_gui_core::devices::Row;
use usbguard_gui_core::first_run;
use usbguard_gui_core::presets::{ApplyFacts, Error, Preset, Presets, Saved};
use usbguard_gui_core::protection::Protection;
use usbguard_gui_core::rule::BroadRule;
use usbguard_gui_core::store::{File, State};
use usbguard_gui_core::text::Message;

use super::view::Shelf;
use super::{
    Answer, PresetsEvent, PresetsStanding, PresetsView, Problem, SavedStore, Services, Turn,
};
use crate::{Event, run};

/// What is known of the Helper's store.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Known {
    /// Not read yet: the first read is running.
    Loading,
    /// No Helper with a store: the files are the presets (ADR 0012).
    NoStore,
    Saved(Saved),
    /// There is a store, but its presets could not be read; why.
    Unreadable(String),
}

/// What keeps the saved presets from being used now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StoreState {
    /// They are being read.
    Loading,
    /// They are known (or there is no store).
    Known,
    /// They could not be read; why, in the system's words.
    Unreadable(String),
}

impl StoreState {
    /// A stable name a frontend decides by: `loading`, `unreadable`, or empty when known.
    #[must_use]
    pub const fn key(&self) -> &'static str {
        match self {
            Self::Loading => "loading",
            Self::Known => "",
            Self::Unreadable(_) => "unreadable",
        }
    }
}

/// A change of the library.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PresetAction {
    Create,
    Generate,
    Rename,
    Duplicate,
    Remove,
    Import,
    Export,
    Save,
    SaveAll,
    Discard,
}

impl PresetAction {
    /// A stable name a frontend decides by.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Create => "create",
            Self::Generate => "generate",
            Self::Rename => "rename",
            Self::Duplicate => "duplicate",
            Self::Remove => "remove",
            Self::Import => "import",
            Self::Export => "export",
            Self::Save => "save",
            Self::SaveAll => "saveAll",
            Self::Discard => "discard",
        }
    }
}

/// What the services thread keeps of the library.
pub(super) struct Library {
    known: Known,
    reading: Turn,
    pub(super) presets: Presets,
    /// The state file, where an import marks its preset "not reviewed" and a delete drops it.
    state: File<State>,
    waiting: bool,
    generating: bool,
    /// The drafts made from the live policy (Save live as), which become the active preset once
    /// they are saved: the Helper names only a saved preset.
    adopt: Vec<String>,
    /// The daemon is reached, as the session last said.
    connected: bool,
    /// The protection state as the session last said it, `None` while it is not known.
    protection: Option<Protection>,
    /// The connected devices as the session last said them.
    devices: Vec<Row>,
    /// The broad rules of the preset the last action imported: shown until the next one.
    imported: Vec<BroadRule>,
    /// The view the frontend was last given.
    shown: Option<PresetsView>,
}

impl Library {
    pub(super) fn new(dir: Option<PathBuf>, state_file: Option<PathBuf>) -> Self {
        Self {
            known: Known::Loading,
            reading: Turn::Idle,
            presets: Presets::open_unknown(dir, state_file.clone()),
            state: File::open(state_file),
            waiting: false,
            generating: false,
            adopt: Vec::new(),
            connected: false,
            protection: None,
            devices: Vec::new(),
            imported: Vec::new(),
            shown: None,
        }
    }
}

/// Reads the saved presets through the Helper. Blocks: for a job's thread.
fn fetch(store: &dyn SavedStore) -> Known {
    match store.read() {
        Ok(None) => Known::NoStore,
        Ok(Some(saved)) => Known::Saved(saved),
        Err(error) => {
            log::warn!("the saved presets cannot be read: {}", error.for_log());
            Known::Unreadable(error.to_string())
        }
    }
}

fn stopped() -> DaemonError {
    DaemonError::Other("the job stopped unexpectedly".to_owned())
}

/// What a change through the Helper hands back once the store was read again: what it was, the
/// preset it made or changed, and how many presets it saved.
type HelperDone = (PresetAction, String, Result<usize, DaemonError>);

impl Services {
    /// This user's presets over the saved ones, as they are known now; never waits for the Helper.
    /// While the store is not known nothing is saved, so nothing can be applied or saved.
    fn open_presets(&self) -> Presets {
        let dir = self.presets_dir.clone();
        match &self.library.known {
            Known::NoStore => Presets::open(dir),
            Known::Saved(saved) => {
                Presets::open_with(dir, Some(saved.clone()), self.state_file.clone())
            }
            Known::Loading | Known::Unreadable(_) => {
                Presets::open_unknown(dir, self.state_file.clone())
            }
        }
    }

    /// Reads the preset files again, over the store as it is known.
    pub(super) fn reopen(&mut self) {
        self.library.presets = self.open_presets();
    }

    /// What the session knows beside the presets that they are shown against: the connection and the
    /// protection as it last said them, and the active preset as the tracker has it.
    fn standing(&self) -> PresetsStanding {
        let presets = &self.library.presets;
        let tracker = &self.active.tracker;
        let active_id = tracker.shown(presets).unwrap_or_default().to_owned();
        PresetsStanding {
            active_name: self.name_of(&active_id),
            facts: ApplyFacts {
                connected: self.library.connected,
                protection: self.library.protection,
                busy: self.active.busy,
                active_id,
                active_status: tracker.status(presets),
            },
            live_unsaved: tracker.offers_save(presets),
            unreviewed: tracker.unreviewed().to_vec(),
            imported_broad: self.library.imported.clone(),
        }
    }

    /// The view of the presets as they are now, handing out `shared`, a copy of them.
    fn view(&self, shared: Arc<Presets>) -> PresetsView {
        let library = &self.library;
        let store = match &library.known {
            Known::Loading => StoreState::Loading,
            Known::NoStore | Known::Saved(_) => StoreState::Known,
            Known::Unreadable(why) => StoreState::Unreadable(why.clone()),
        };
        let kept = Shelf {
            store,
            waiting: library.waiting,
            generating: library.generating,
            editing: !self.editing.is_empty(),
            devices: library.devices.clone(),
            ids: Arc::clone(&self.ids),
        };
        PresetsView::build(shared, &library.presets, kept, &self.standing())
    }

    /// Sends the presets as they are now.
    pub(super) fn show_library(&mut self) {
        let view = self.view(Arc::new(self.library.presets.clone()));
        self.library.shown = Some(view.clone());
        self.emit(Event::Presets(PresetsEvent::Library(view)));
    }

    /// Sends the presets again when what they are shown against changed what the view says of them: the
    /// connection, the protection, the active preset or the preset just imported.
    pub(super) fn refresh_library(&mut self) {
        let Some(shown) = &self.library.shown else {
            return;
        };
        if self.view(Arc::clone(&shown.presets)) != *shown {
            self.show_library();
        }
    }

    /// The daemon is reached, or no longer is.
    pub(super) fn library_connected(&mut self, connected: bool) {
        if self.library.connected == connected {
            return;
        }
        self.library.connected = connected;
        self.refresh_library();
    }

    /// The connected devices, which an editor's Add rule offers.
    pub(super) fn library_devices(&mut self, devices: Vec<Row>) {
        if self.library.devices == devices {
            return;
        }
        self.library.devices = devices;
        // why: the presets did not change, so the view goes out over the copy of them the frontend already has
        // and no new copy is made for a device that came or went
        let Some(shown) = &self.library.shown else {
            return;
        };
        let view = self.view(Arc::clone(&shown.presets));
        if view != *shown {
            self.library.shown = Some(view.clone());
            self.emit(Event::Presets(PresetsEvent::Library(view)));
        }
    }

    /// The protection state, `None` while it is not known: nothing is applied while it is Paused.
    pub(super) fn library_protection(&mut self, protection: Option<Protection>) {
        // why: the protection is said again every second while Paused, as its time left changes
        if self.library.protection == protection {
            return;
        }
        self.library.protection = protection;
        self.refresh_library();
    }

    /// Why no preset is reviewed or applied now, when the window does not let one be: Paused is on, or the
    /// daemon is not reached. A frontend hears of either a moment after the session, so it may still ask.
    pub(super) fn shut(&self) -> Option<Failure> {
        if self.library.protection == Some(Protection::Paused) {
            Some(Failure::Paused)
        } else if self.library.connected {
            None
        } else {
            Some(Failure::Change(first_run::Failure::Daemon {
                error: DaemonError::NotRunning,
                unfinished: false,
            }))
        }
    }

    /// The user's next action after an import: the broad rules of what it imported are no longer shown.
    pub(super) fn forget_imported(&mut self) {
        self.library.imported.clear();
    }

    /// Whether the saved presets are known, so a change can go into the store.
    const fn store_known(&self) -> bool {
        matches!(self.library.known, Known::NoStore | Known::Saved(_))
    }

    /// Reads the saved presets again. When a read is running another one follows it, so a change
    /// made through the Helper meanwhile is in what is read.
    pub(super) fn read_store(&mut self) {
        if self.library.reading != Turn::Idle {
            self.library.reading = Turn::Again;
            return;
        }
        self.library.reading = Turn::Running;
        let store = Arc::clone(&self.store);
        let started = self.job(
            "usbguard-presets-read",
            move || fetch(&*store),
            || Known::Unreadable(stopped().to_string()),
            Self::store_read,
        );
        if !started {
            self.library.reading = Turn::Idle;
        }
    }

    /// A read answered. When another was asked for meanwhile, or a change through the Helper
    /// answered with what it read after the change, this answer may be older than what is known:
    /// it is dropped and the store read again.
    fn store_read(&mut self, known: Known) {
        let again = self.library.reading == Turn::Again;
        self.library.reading = Turn::Idle;
        if again {
            self.read_store();
            return;
        }
        self.library.known = known;
        self.reopen();
        self.presets_changed();
    }

    /// After a panic on the services thread: no read or change through the Helper is waited for.
    pub(super) fn library_recover(&mut self) {
        self.library.reading = Turn::Idle;
        self.library.waiting = false;
        self.library.generating = false;
    }

    /// Reads the presets again from what is on disk, and the store when it is not known.
    pub(super) fn reload(&mut self) {
        self.reopen();
        self.presets_changed();
        if matches!(self.library.known, Known::Loading | Known::Unreadable(_)) {
            self.read_store();
        }
    }

    pub(super) fn name_of(&self, id: &str) -> String {
        self.library
            .presets
            .get(id)
            .map_or_else(String::new, |p| p.name().to_owned())
    }

    /// Tells every service the presets as they are now, and the frontend how a change ended.
    fn announce(&mut self, action: PresetAction, id: String, answer: Answer) {
        self.presets_changed();
        self.emit(Event::Presets(PresetsEvent::Done { action, id, answer }));
    }

    /// How a change made here ended.
    fn done(&mut self, action: PresetAction, result: Result<String, Error>) {
        let (id, answer) = match result {
            Ok(id) => {
                let preset = self.name_of(&id);
                let message = match action {
                    PresetAction::Export => Some(Message::Exported { preset }),
                    PresetAction::Generate => Some(Message::Generated { preset }),
                    _ => None,
                };
                (id, Answer::done(message))
            }
            Err(error) => {
                log::warn!(
                    "presets: {}: {}: {}",
                    action.key(),
                    error.key(),
                    error.detail()
                );
                (
                    String::new(),
                    Answer::failed(&error, Some(Message::library_error(&error))),
                )
            }
        };
        self.announce(action, id, answer);
    }

    /// How a change through the Helper ended, once the store was read again.
    fn helper_done(&mut self, (action, id, result): HelperDone) {
        let (id, answer) = match result {
            Ok(count) => {
                let message = match action {
                    PresetAction::Save => Some(Message::PresetSaved {
                        preset: self.name_of(&id),
                    }),
                    PresetAction::SaveAll => Some(Message::PresetsSaved { count }),
                    _ => None,
                };
                (id, Answer::done(message))
            }
            Err(error) => {
                let problem = Problem::of_helper(&error);
                log::warn!("presets: {}: {problem:?}: {error}", action.key());
                (
                    String::new(),
                    Answer::failed(problem, Some(Message::helper_failure(&error))),
                )
            }
        };
        self.announce(action, id, answer);
    }

    /// Runs `work` (a change through the Helper, which may wait at a password prompt) as a job
    /// that then reads the saved presets again, and hands what it returned to `then` on the
    /// services thread, before the presets are read again here. One at a time.
    fn through_helper<T: Send + 'static>(
        &mut self,
        work: impl FnOnce(&dyn SavedStore) -> T + Send + 'static,
        panicked: impl FnOnce() -> T + Send + 'static,
        then: impl FnOnce(&mut Self, T) -> HelperDone + Send + 'static,
    ) {
        if self.library.waiting {
            return;
        }
        self.library.waiting = true;
        self.show_library();
        let store = Arc::clone(&self.store);
        let started = self.job(
            "usbguard-presets-helper",
            move || {
                let answer = work(&*store);
                (answer, fetch(&*store))
            },
            move || (panicked(), Known::Unreadable(stopped().to_string())),
            move |s, (answer, known)| {
                s.library.waiting = false;
                let done = then(s, answer);
                s.library.known = known;
                if s.library.reading != Turn::Idle {
                    // a read that started before the change may answer after it
                    s.library.reading = Turn::Again;
                }
                s.reopen();
                s.helper_done(done);
            },
        );
        if !started {
            self.library.waiting = false;
            self.show_library();
        }
    }

    /// The draft `old` is in the store as `new`: the draft goes unless it was edited while the
    /// prompt was open (then it stays, as changes to `new`), and the "not reviewed" mark follows a
    /// changed id. A draft made from the live policy is named to the Helper as the active preset,
    /// which it becomes only if it still equals the live policy.
    fn took_in(&mut self, old: &str, new: &str, sent: &str) {
        match self.library.presets.discard_if(old, new, sent) {
            Ok(true) => {}
            Ok(false) => log::info!("presets: edited while saving; the newer edits stay a draft"),
            Err(error) => log::warn!("presets: the saved draft stays: {}", error.key()),
        }
        let before = self.library.adopt.len();
        self.library.adopt.retain(|id| id != old);
        if self.library.adopt.len() != before {
            self.ask(run::Input::SetActivePreset(new.to_owned()));
        }
        if old != new
            && let Err(problem) = self.library.state.update(|state| state.moved(old, new))
        {
            log::warn!(
                "state file: the preset's new id is not noted: {}",
                problem.key()
            );
        }
    }

    /// The draft `id`, made from the live policy, is to be the active preset once it is saved.
    pub(super) fn adopt_when_saved(&mut self, id: String) {
        self.library.adopt.push(id);
    }

    /// A removed preset's draft, if it has one, and its unreviewed mark go with it.
    fn drop_draft(&mut self, id: &str) {
        if let Err(error) = self.library.presets.discard(id)
            && error != Error::NotFound
        {
            log::warn!("presets: the draft stays: {}", error.key());
        }
        if let Err(problem) = self.library.state.update(|s| s.drop_unreviewed(id)) {
            log::warn!("state file: the mark is not dropped: {}", problem.key());
        }
    }

    pub(super) fn create(&mut self, name: &str, rules: &str) {
        let result = self.library.presets.create(name, rules);
        self.done(PresetAction::Create, result);
    }

    pub(super) fn rename(&mut self, id: String, name: &str) {
        if self.library.presets.is_saved(&id) {
            let name = name.trim().to_owned();
            if let Some(problem) = self.library.presets.name_problem(&name, Some(&id)) {
                self.done(PresetAction::Rename, Err(Error::Name(problem)));
                return;
            }
            self.through_helper(
                move |store| {
                    let result = store.rename(&id, &name);
                    (id, result)
                },
                || (String::new(), Err(stopped())),
                |_, (id, result)| (PresetAction::Rename, id, result.map(|()| 0)),
            );
            return;
        }
        let result = self.library.presets.rename(&id, name).map(|()| id);
        self.done(PresetAction::Rename, result);
    }

    pub(super) fn duplicate(&mut self, id: &str, name: &str) {
        let result = self.library.presets.duplicate(id, name);
        self.done(PresetAction::Duplicate, result);
    }

    pub(super) fn remove(&mut self, id: String) {
        let presets = &self.library.presets;
        if presets.is_saved(&id) || presets.damaged().iter().any(|d| d.saved && d.id == id) {
            self.through_helper(
                move |store| {
                    let result = store.delete(&id);
                    (id, result)
                },
                || (String::new(), Err(stopped())),
                |s, (id, result)| {
                    if result.is_ok() {
                        s.drop_draft(&id);
                    }
                    (PresetAction::Remove, id, result.map(|()| 0))
                },
            );
            return;
        }
        let library = &mut self.library;
        let result = library
            .presets
            .delete_unmarking(&id, &mut library.state)
            .map(|dropped| {
                if let Some(problem) = dropped {
                    log::warn!("state file: the mark is not dropped: {}", problem.key());
                }
                id
            });
        self.done(PresetAction::Remove, result);
    }

    pub(super) fn import(&mut self, path: &Path) {
        // the file may have been made by another copy of the app meanwhile: import into what is on disk
        self.reopen();
        let library = &mut self.library;
        let result = library
            .presets
            .import_marked(path, &mut library.state)
            .map(|(id, marked)| {
                if let Some(problem) = marked {
                    log::warn!("state file: not marked not reviewed: {}", problem.key());
                }
                id
            });
        let (id, answer) = match result {
            Ok(id) => {
                let preset = self.name_of(&id);
                self.library.imported = self
                    .library
                    .presets
                    .get(&id)
                    .map_or_default(Preset::broad_rules);
                (id, Answer::done(Some(Message::Imported { preset })))
            }
            Err(error) => {
                log::warn!("presets: import: {}: {}", error.key(), error.detail());
                (
                    String::new(),
                    Answer::failed(&error, Some(Message::import_error(&error))),
                )
            }
        };
        self.announce(PresetAction::Import, id, answer);
    }

    pub(super) fn export(&mut self, id: String, path: &Path) {
        let result = self.library.presets.export(&id, path).map(|()| id);
        self.done(PresetAction::Export, result);
    }

    pub(super) fn save(&mut self, id: String) {
        if !self.store_known() {
            return;
        }
        let Some((sent, name, text)) = self.library.presets.save_request(&id) else {
            self.done(PresetAction::Save, Err(Error::NotFound));
            return;
        };
        let kept = text.clone();
        self.through_helper(
            move |store| store.save(&sent, &name, &text),
            || Err(stopped()),
            move |s, result| {
                if let Ok(new) = &result {
                    s.took_in(&id, new, &kept);
                }
                let new = result.as_ref().map_or_else(|_| String::new(), Clone::clone);
                (PresetAction::Save, new, result.map(|_| 0))
            },
        );
    }

    pub(super) fn save_all(&mut self) {
        if !self.store_known() {
            return;
        }
        let presets = &self.library.presets;
        let requests: Vec<(String, (String, String, String))> = presets
            .presets()
            .iter()
            .filter_map(|p| Some((p.id().to_owned(), presets.save_request(p.id())?)))
            .collect();
        if requests.is_empty() {
            self.done(PresetAction::SaveAll, Err(Error::NotFound));
            return;
        }
        self.through_helper(
            move |store| {
                let mut taken = Vec::new();
                for (old, (sent, name, text)) in requests {
                    match store.save(&sent, &name, &text) {
                        Ok(new) => taken.push((old, new, text)),
                        Err(error) => return (taken, Err(error)),
                    }
                }
                (taken, Ok(()))
            },
            || (Vec::new(), Err(stopped())),
            |s, (taken, result)| {
                for (old, new, text) in &taken {
                    s.took_in(old, new, text);
                }
                (
                    PresetAction::SaveAll,
                    String::new(),
                    result.map(|()| taken.len()),
                )
            },
        );
    }

    pub(super) fn discard(&mut self, id: String) {
        let result = self.library.presets.discard(&id).map(|()| id);
        self.done(PresetAction::Discard, result);
    }

    /// A preset that allows the devices that are allowed now, read by a job.
    pub(super) fn generate(&mut self, name: String) {
        if self.library.generating {
            return;
        }
        if let Some(problem) = self.library.presets.name_problem(&name, None) {
            self.done(PresetAction::Generate, Err(Error::Name(problem)));
            return;
        }
        self.library.generating = true;
        self.show_library();
        let jobs = Arc::clone(&self.jobs);
        let started = self.job(
            "usbguard-presets-generate",
            move || jobs.connected(),
            || Err(super::first_run::stopped(false)),
            move |s, result| {
                s.library.generating = false;
                match result {
                    Ok(devices) => {
                        log::info!("presets: generating from {} devices", devices.len());
                        let made = s.library.presets.create_from_devices(&name, &devices);
                        s.done(PresetAction::Generate, made);
                    }
                    Err(failure) => {
                        log::warn!(
                            "presets: generating failed: {}: {}",
                            failure.key(),
                            failure.raw()
                        );
                        let answer =
                            Answer::failed(&failure, Some(Message::devices_failure(&failure)));
                        s.announce(PresetAction::Generate, String::new(), answer);
                    }
                }
            },
        );
        if !started {
            self.library.generating = false;
            self.show_library();
        }
    }
}
