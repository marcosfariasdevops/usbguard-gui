//! The services of the session (#233, ADR 0024): the preset library, the active preset, the rule
//! editor and the first run. They share one thread, the services thread, which keeps the presets
//! with what is known of the Helper's store (ADR 0020), the active preset's tracker (ADR 0025) and
//! the first-run assistant's state. It hears the session's events about the connection, the rules
//! and the Helper, and when one service changes the presets the others see it at once.
//!
//! A job that reaches the daemon, or waits at a password prompt, runs on a thread of its own with a
//! connection of its own, so it never holds up the connection loop or another service; its answer
//! goes back to the services thread, and every answer reaches the frontend as an [`Event`] on its
//! UI thread. A job that panics still answers, as a failure.

mod active;
mod answer;
mod editor;
mod first_run;
mod jobs;
mod library;
mod questions;
mod store;
#[cfg(test)]
pub mod tests;
mod view;

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender};
use std::thread;

use usbguard_gui_core::apply::Store;
use usbguard_gui_core::daemon::{DeviceHandle, SystemBus};
use usbguard_gui_core::devices::UsbIds;
use usbguard_gui_core::editor::Action;
use usbguard_gui_core::ports::Entry;
use usbguard_gui_core::ports::templates::Choice;
use usbguard_gui_core::presets::presets_dir;
use usbguard_gui_core::store::Dirs;

use crate::run::{self, Out};
use crate::{Event, Section, Session};

pub use active::ActiveView;
pub use answer::{Answer, Problem};
pub use editor::{EditChange, EditRequest};
pub use first_run::{FirstRunEvent, Guide};
pub use jobs::{Jobs, Reach};
pub use library::{PresetAction, StoreState};
pub use store::{SavedStore, SystemStore};
pub use view::{ModifiedNotice, PresetRules, PresetsStanding, PresetsView};

/// What the services run on: the real system ([`ServiceParts::system`]), or fakes in a test.
pub struct ServiceParts<C> {
    /// A new bus for each job, so a job that waits at a password prompt holds nothing else up.
    pub bus: Box<dyn Fn() -> C + Send + Sync>,
    /// The Helper's preset store (ADR 0020).
    pub store: Arc<dyn SavedStore>,
    /// This user's preset files (ADR 0012), drafts while the Helper keeps a store.
    pub presets_dir: Option<PathBuf>,
    /// This user's state file (ADR 0009): the presets not reviewed and the preset an unfinished
    /// apply was moving to.
    pub state_file: Option<PathBuf>,
    /// Where the record of a rule change that is under way is kept (ADR 0015).
    pub journal: Option<Store>,
}

impl ServiceParts<SystemBus> {
    /// The system bus, the Helper's store on it and the files in this user's directories.
    #[must_use]
    pub fn system(dirs: &Dirs) -> Self {
        Self {
            bus: Box::new(SystemBus::new),
            store: Arc::new(SystemStore),
            presets_dir: presets_dir(dirs),
            state_file: dirs.state(),
            journal: Store::in_state_dir(dirs),
        }
    }
}

/// What the preset services tell the frontend.
#[derive(Clone, Debug, PartialEq)]
pub enum PresetsEvent {
    /// The presets as they are now, after any change, whoever made it.
    Library(PresetsView),
    /// A change of the library ended; `id` is the preset it made or changed.
    Done {
        action: PresetAction,
        id: String,
        answer: Answer,
    },
    /// The active preset and how the live policy stands against it.
    Active(ActiveView),
    /// A review of applying the preset `id` ended: what applying it would do, or why not. It answers
    /// [`Session::review_preset`], and follows by itself an apply that was refused for a lock-out:
    /// each answers the user's Apply, so a frontend tells why one did not go through and keeps no
    /// preset of its own to match it against. One asked while another review or an apply runs is
    /// not made. One that went through is followed by Apply's question ([`crate::Asking::Apply`]).
    Reviewed {
        id: String,
        answer: Answer,
        review: Option<Box<usbguard_gui_core::active::Review>>,
    },
    /// Applying the preset `id` ended. After [`Problem::Lockout`] the session reviews the preset
    /// again by itself, and Apply's question follows that review; `unfinished`: some writes went
    /// through and the change is left to settle.
    Applied {
        id: String,
        answer: Answer,
        unfinished: bool,
    },
    /// Save into preset (`into`) or the live rules saved as a preset ended.
    ActiveSaved { into: bool, answer: Answer },
    /// An edit of the rule editor ended. `tag` is the request's; `action` is what the edit was;
    /// `position` is the rule's place after the edit. An edit that would leave no keyboard or
    /// mouse waits for the answer to its question ([`crate::Asking::Edit`], or
    /// [`crate::Asking::Template`] for a port's template) and ends after it; cancelled, it ends
    /// as [`Problem::Lockout`] with nothing to tell.
    Edited {
        tag: u64,
        action: Action,
        answer: Answer,
        position: Option<usize>,
    },
}

/// A job that runs one at a time: idle, running, or running and asked for again meanwhile.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Turn {
    #[default]
    Idle,
    Running,
    Again,
}

/// What reaches the services thread.
pub enum Input {
    /// An event of the session's that a service follows.
    Heard(Box<Event>),
    /// A command, or a job's answer, to run on the services thread.
    Do(Box<dyn FnOnce(&mut Services) + Send>),
    Stop,
}

/// Whether a service follows the session's `event`.
pub const fn hears(event: &Event) -> bool {
    matches!(
        event,
        Event::Connection(_)
            | Event::PolicyEmpty(_)
            | Event::Devices { .. }
            | Event::Protection(_)
            | Event::Rules(_)
            | Event::Helper(_)
            | Event::AllowAlwaysStarted
            | Event::AllowAlwaysEnded { .. }
    )
}

/// What the services thread starts from.
pub struct Setup {
    pub out: Out,
    pub session: Sender<run::Input>,
    pub me: Sender<Input>,
    pub jobs: Arc<dyn Jobs>,
    pub store: Arc<dyn SavedStore>,
    pub ids: UsbIds,
    pub presets_dir: Option<PathBuf>,
    pub state_file: Option<PathBuf>,
    pub journal: Option<Store>,
}

/// What the services thread keeps.
pub struct Services {
    out: Out,
    /// The session thread, for what the services ask of it.
    session: Sender<run::Input>,
    me: Sender<Input>,
    jobs: Arc<dyn Jobs>,
    store: Arc<dyn SavedStore>,
    ids: Arc<UsbIds>,
    presets_dir: Option<PathBuf>,
    state_file: Option<PathBuf>,
    journal: Option<Store>,
    library: library::Library,
    active: active::Active,
    first: first_run::FirstRun,
    /// The edits waited for, by tag, with the action each answer names.
    editing: Vec<(u64, Action)>,
    /// The changes that wait for the answer to their question.
    held: questions::Held,
}

/// Runs the services thread until the session is stopped. A panic in what it runs is logged and
/// ends whatever was waited for as a failure; the services go on.
pub fn run(setup: Setup, inbox: &Receiver<Input>) {
    let mut services = Services::new(setup);
    guarded(&mut services, |s| {
        s.presets_changed();
        s.show_guide();
        s.read_store();
    });
    while let Ok(input) = inbox.recv() {
        match input {
            Input::Heard(event) => guarded(&mut services, move |s| s.hear(*event)),
            Input::Do(work) => guarded(&mut services, work),
            Input::Stop => return,
        }
    }
}

/// Runs `work` on the services; after a panic in it, [`Services::recover`].
fn guarded(services: &mut Services, work: impl FnOnce(&mut Services)) {
    if catch_unwind(AssertUnwindSafe(|| work(services))).is_err() {
        log::error!("a preset service panicked; what it was doing ends as a failure");
        if catch_unwind(AssertUnwindSafe(|| services.recover())).is_err() {
            log::error!("the preset services could not recover from a panic");
        }
    }
}

impl Services {
    fn new(setup: Setup) -> Self {
        let library = library::Library::new(setup.presets_dir.clone(), setup.state_file.clone());
        let active = active::Active::new(setup.state_file.clone());
        Self {
            out: setup.out,
            session: setup.session,
            me: setup.me,
            jobs: setup.jobs,
            store: setup.store,
            ids: Arc::new(setup.ids),
            presets_dir: setup.presets_dir,
            state_file: setup.state_file,
            journal: setup.journal,
            library,
            active,
            first: first_run::FirstRun::default(),
            editing: Vec::new(),
            held: questions::Held::default(),
        }
    }

    /// Nothing is waited for any more: each edit waited for ends as a failure, and the busy marks
    /// are cleared and shown.
    fn recover(&mut self) {
        self.library_recover();
        self.active_recover();
        self.first_run_recover();
        self.editor_recover();
        self.presets_changed();
    }

    fn emit(&self, event: Event) {
        self.out.emit(event);
    }

    /// Asks the session thread.
    fn ask(&self, input: run::Input) {
        // why: a failed send means the session thread has ended, and there is nobody left to ask
        self.session.send(input).ok();
    }

    /// Runs `work` on a thread of its own and hands its answer to `then` on the services thread;
    /// `panicked` is the answer when it panics. `false` when the thread could not start.
    fn job<R: Send + 'static>(
        &self,
        name: &'static str,
        work: impl FnOnce() -> R + Send + 'static,
        panicked: impl FnOnce() -> R + Send + 'static,
        then: impl FnOnce(&mut Self, R) + Send + 'static,
    ) -> bool {
        let me = self.me.clone();
        let started = thread::Builder::new().name(name.to_owned()).spawn(move || {
            let answer = catch_unwind(AssertUnwindSafe(work)).unwrap_or_else(|_| {
                log::error!("the {name} job panicked");
                panicked()
            });
            // why: a failed send means the services thread has ended, and nobody is left to tell
            me.send(Input::Do(Box::new(move |services| then(services, answer))))
                .ok();
        });
        match started {
            Ok(_) => true,
            Err(error) => {
                log::error!("cannot start the {name} thread: {error}");
                false
            }
        }
    }

    fn hear(&mut self, event: Event) {
        match event {
            Event::Connection(state) => {
                self.connection(&state);
                self.library_connected(state.is_connected());
                self.withdraw_gone(None, Some(state.is_connected()));
            }
            Event::PolicyEmpty(empty) => self.policy_empty(empty),
            Event::Devices { rows, .. } => self.library_devices(rows),
            Event::Protection(view) => self.library_protection(view.shown),
            Event::Rules(rules) => self.listed(rules),
            Event::Helper(state) => self.helper_state(state),
            Event::AllowAlwaysStarted => self.allow_always_started(),
            Event::AllowAlwaysEnded { changed } => self.allow_always_ended(changed),
            _ => {}
        }
    }

    /// The presets changed: every service sees them as they are now.
    fn presets_changed(&mut self) {
        self.check_marks();
        self.show_library();
        self.show_active();
        self.withdraw_gone(None, None);
    }
}

/// The preset library, the active preset, the rule editor and the first run (#233).
impl Session {
    pub(crate) fn service(&self, work: impl FnOnce(&mut Services) + Send + 'static) {
        // why: a failed send means the services thread has ended, and there is nothing left to ask
        self.services.send(Input::Do(Box::new(work))).ok();
    }

    /// An action of the user's on the presets: the broad rules of a preset imported before it are no longer
    /// shown, and the presets are sent again when that changed their view.
    fn preset_action(&self, work: impl FnOnce(&mut Services) + Send + 'static) {
        self.service(move |s| {
            s.forget_imported();
            work(s);
            s.refresh_library();
        });
    }

    /// A preset made from the text of a rule file (empty: no rules). Answered by
    /// [`PresetsEvent::Done`], as is every change of the library.
    pub fn create_preset(&self, name: String, rules: String) {
        self.preset_action(move |s| s.create(&name, &rules));
    }

    /// A preset that allows the devices connected and allowed now.
    pub fn generate_preset(&self, name: String) {
        self.preset_action(move |s| s.generate(name));
    }

    /// Renames a preset: a draft here, a saved one through the Helper (one password prompt).
    pub fn rename_preset(&self, id: String, name: String) {
        self.preset_action(move |s| s.rename(id, &name));
    }

    /// A copy of a preset under another name.
    pub fn duplicate_preset(&self, id: String, name: String) {
        self.preset_action(move |s| s.duplicate(&id, &name));
    }

    /// Deletes a preset: a draft here, a saved one through the Helper (one password prompt).
    pub fn remove_preset(&self, id: String) {
        self.preset_action(move |s| s.remove(id));
    }

    /// Makes a preset from the rule file at `path`, named after the file; it is never applied.
    pub fn import_preset(&self, path: PathBuf) {
        self.preset_action(move |s| s.import(&path));
    }

    /// Writes the preset `id` to `path` as `USBGuard` rule text.
    pub fn export_preset(&self, id: String, path: PathBuf) {
        self.preset_action(move |s| s.export(id, &path));
    }

    /// Save: the draft `id` goes into the Helper's store (one password prompt).
    pub fn save_preset(&self, id: String) {
        self.preset_action(move |s| s.save(id));
    }

    /// Save All: every draft in turn, until one is refused or dismissed.
    pub fn save_all_presets(&self) {
        self.preset_action(Services::save_all);
    }

    /// Drops the unsaved changes of a saved preset, or a draft never saved.
    pub fn discard_preset(&self, id: String) {
        self.preset_action(move |s| s.discard(id));
    }

    /// Reads the Helper's store again, after it could not be read.
    pub fn read_saved_presets(&self) {
        self.service(Services::read_store);
    }

    /// The user's Discard of what is typed in a preset's text: reads the preset files again, so
    /// the text shown is the file's.
    pub fn reload_presets(&self) {
        self.service(Services::reload);
    }

    /// A frontend opened the editor of a preset: the session reads the preset files again, since
    /// one may have changed outside the app since it was read. Answered by
    /// [`PresetsEvent::Library`] when that changed anything.
    pub fn preset_editor_opened(&self) {
        self.service(Services::reload);
    }

    /// The window shows `section`, which the user chose. The session does what its page needs:
    /// the rules are listed again for Rules, since the daemon says nothing when they change, and
    /// the devices to choose from are listed again when the first run's page comes up over the
    /// section ([`Guide::over`]) and was not over the one shown before, so what the user ticked
    /// stays while the page does.
    pub fn section_shown(&self, section: Section) {
        self.service(move |s| s.section_shown(section));
    }

    /// What applying the preset `id` would do, from reads only; answered by
    /// [`PresetsEvent::Reviewed`] and, when it could be reviewed, Apply's question
    /// ([`crate::Asking::Apply`]), which the session holds the apply for.
    pub fn review_preset(&self, id: String) {
        self.preset_action(move |s| s.review(id));
    }

    /// Moves the live policy to the preset `id` without its review; answered by
    /// [`PresetsEvent::Applied`]. One that would leave no keyboard or mouse is refused, and the
    /// review that follows asks Apply's question. A frontend asks for the review first
    /// ([`Session::review_preset`]) and answers that question.
    pub fn apply_preset(&self, id: String) {
        self.preset_action(move |s| s.apply(id, false));
    }

    /// Save into preset: the active preset's rules become the live ones. Answered by
    /// [`PresetsEvent::ActiveSaved`].
    pub fn save_into_preset(&self) {
        self.preset_action(Services::save_into);
    }

    /// Makes a preset of the live rules, which becomes the active one with the Helper.
    pub fn save_live_as(&self, name: String) {
        self.preset_action(move |s| s.save_live_as(&name));
    }

    /// An edit of a preset's rules; answered by [`PresetsEvent::Edited`], after
    /// [`crate::Asking::Edit`]'s question when it would leave no keyboard or mouse.
    pub fn edit_preset(&self, request: EditRequest) {
        self.preset_action(move |s| s.edit(request));
    }

    /// Writes a rule template for `port`, a port of the last [`crate::PortsView`], at the top of the active
    /// preset in place of the port's old one (#21). The session names the preset and makes the edit from its
    /// rules as they are now. Answered by [`PresetsEvent::Edited`] with the tag this returns and
    /// [`Action::PortTemplate`], then by [`Event::Ports`] with the port's template; one that would leave no
    /// keyboard or mouse asks [`crate::Asking::Template`]'s question first.
    pub fn write_port_template(&self, port: &Entry, choice: Choice) -> u64 {
        let tag = editor::next_tag();
        let named = (
            port.port.id.clone(),
            port.port.via_ports().map(str::to_owned).collect(),
        );
        self.preset_action(move |s| s.port_template(tag, named, choice));
        tag
    }

    /// Reviews what writing the rules for the `chosen` devices would do; only the latest choice
    /// is answered.
    pub fn review_choice(&self, chosen: Vec<DeviceHandle>) {
        self.service(move |s| s.review_choice(chosen));
    }

    /// Writes the rules for the `chosen` devices and allows them now.
    pub fn generate_policy(&self, chosen: Vec<DeviceHandle>) {
        self.service(move |s| s.generate_policy(chosen));
    }

    /// The Retry of the interrupted change's page: looks for the record again and connects again.
    pub fn retry_interrupted(&self) {
        self.service(|s| s.follow(first_run::Next::CheckAndReconnect));
    }

    /// Settles an interrupted change: `restore` the old rules, or finish it. One that would leave
    /// no keyboard or mouse asks [`crate::Asking::Settle`]'s question first.
    pub fn settle_interrupted(&self, restore: bool) {
        self.service(move |s| s.settle(restore, false));
    }

    /// The user skipped writing a first policy: the guide leaves that page until the next
    /// connection.
    pub fn skip_first_run(&self) {
        self.service(Services::skip);
    }
}

/// Why the record of a change under way cannot be kept: there is no state directory.
fn no_journal() -> String {
    "no state directory: XDG_STATE_HOME and HOME are unset".to_owned()
}
