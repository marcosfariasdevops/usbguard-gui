//! The active preset (#23) as a `QObject`: which preset the Helper says the live policy was last
//! moved to (ADR 0025), whether it still equals it, and applying a preset. Everything it decides is `usbguard_gui_core::active`;
//! this file converts and forwards.
//!
//! The live rules come from the connection loop's listings (on connecting, on window focus, on the
//! page's timer, after each request), which [`listed`] hands over from the connection thread, the
//! way `rules.rs` gets them. An Allow always is announced by [`allow_always_started`] and
//! [`allow_always_ended`], so its rule can go into a preset that is not modified. A review or an
//! apply runs on a thread of its own with its own connection, as the first-run assistant's do.

use core::pin::Pin;
use std::sync::Mutex;
use std::thread;

use cxx_qt::{CxxQtThread, CxxQtType, Threading};
use cxx_qt_lib::QString;
use usbguard_gui_core::active::{self, Failure, Heard, Review, Tracker};
use usbguard_gui_core::apply::{Outcome, Resolution, Store, Via};
use usbguard_gui_core::connection::Connector;
use usbguard_gui_core::daemon::{Error, RuleLine, SystemBus};
use usbguard_gui_core::first_run;
use usbguard_gui_core::presets::{Preset, Presets};
use usbguard_gui_core::protect::HelperState;
use usbguard_gui_core::rule::broad_json;
use usbguard_gui_core::store::{File, State, state_path};
use usbguard_gui_core::text::Message;

use crate::helper::{self, Ask};
use crate::saved;
use crate::text as words;

static LINK: Mutex<Option<CxxQtThread<ffi::ActivePreset>>> = Mutex::new(None);

fn link() -> Option<CxxQtThread<ffi::ActivePreset>> {
    // why: nothing panics while holding the lock, so it is never poisoned; if it were, the data is still plain
    LINK.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
}

/// Runs on the connection thread: a listing arrived, or failed (`None`: the rules are not known).
pub fn listed(result: &Result<Vec<RuleLine>, Error>) {
    if let Some(object) = link() {
        let live = result.as_ref().ok().cloned();
        // why: a failed queue means the object is gone, and nobody is left to tell
        object.queue(move |object| object.heard(live)).ok();
    }
}

/// Runs on any thread: the Helper's state was read (ADR 0025); `None` without a Helper that
/// answers, and then there is no active preset.
pub fn helper_state(state: Option<&HelperState>) {
    if let Some(object) = link() {
        let active = state.and_then(|state| state.active_preset.clone());
        let helper = state.is_some();
        // why: a failed queue means the object is gone, and nobody is left to tell
        object
            .queue(move |mut object| {
                object
                    .as_mut()
                    .rust_mut()
                    .tracker
                    .set_active(active, helper);
                object.show();
            })
            .ok();
    }
}

/// Runs on any thread: an Allow always was sent to the loop.
pub fn allow_always_started() {
    if let Some(object) = link() {
        // why: as above
        object
            .queue(|mut object| {
                let rust = object.as_mut().rust_mut();
                let rust = rust.get_mut();
                rust.tracker.allow_always_started(&rust.presets);
            })
            .ok();
    }
}

/// Runs on the connection thread, before the listing that follows the request: an Allow always
/// ended; `changed`: it may have written to the policy.
pub fn allow_always_ended(changed: bool) {
    if let Some(object) = link() {
        // why: as above
        object
            .queue(move |mut object| {
                object
                    .as_mut()
                    .rust_mut()
                    .tracker
                    .allow_always_ended(changed);
            })
            .ok();
    }
}

#[cxx_qt::bridge]
mod ffi {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        /// The active preset, as the Helper keeps it. `activeId` and `activeName` are empty when
        /// there is none: without the Helper, or when the preset cannot be read. `status` is
        /// `none`, `unknown` (the live rules are not known now), `active` or `modified`.
        /// `offerSave`: there is no active preset and no preset equals the live rules, so saving them
        /// as a preset is offered. `busy` is true while a review or an apply runs.
        ///
        /// The last review (`reviewDone`): `added`, `removed` and `moved` are rules, one per line,
        /// with their counts; `prompts` is how many password prompts applying costs (one with the
        /// helper); `lockout` names the input devices that would stop working, one per line;
        /// `heldHub`, `heldCondition` and `heldUnapplicable` name the devices the change leaves as
        /// they are, one per line, by reason (with `...Count`).
        ///
        /// `broad` is the broad rules the last review found among those the apply adds or moves,
        /// as JSON `[{rule, kinds}]`. `unreviewed` is the ids of the imported presets not applied
        /// since, one per line.
        #[qobject]
        #[qml_element]
        #[qproperty(QString, active_id)]
        #[qproperty(QString, active_name)]
        #[qproperty(QString, status)]
        #[qproperty(bool, offer_save)]
        #[qproperty(bool, busy)]
        #[qproperty(QString, added)]
        #[qproperty(QString, removed)]
        #[qproperty(QString, moved)]
        #[qproperty(i32, added_count)]
        #[qproperty(i32, removed_count)]
        #[qproperty(i32, moved_count)]
        #[qproperty(i32, prompts)]
        #[qproperty(QString, lockout)]
        #[qproperty(QString, held_hub)]
        #[qproperty(i32, held_hub_count)]
        #[qproperty(QString, held_condition)]
        #[qproperty(i32, held_condition_count)]
        #[qproperty(QString, held_unapplicable)]
        #[qproperty(i32, held_unapplicable_count)]
        #[qproperty(QString, broad)]
        #[qproperty(QString, unreviewed)]
        type ActivePreset = super::ActivePresetRust;

        /// A review ended: `key` is `ok`, `notFound`, `notSaved` (with the helper's store, a draft
        /// never saved: only a saved preset is applied, ADR 0020), `unparsed`, `paused`, `denied`,
        /// `notRunning` or `error`. `text` says what went wrong, empty for `ok`.
        #[qsignal]
        fn review_done(self: Pin<&mut ActivePreset>, id: &QString, key: &QString, text: &QString);

        /// An apply ended: `key` is `done`, as `reviewDone`, `lockout` (`names`, one per line),
        /// `pending`, `journal` or `rejected`. `unfinished`: some writes went through and the change is left to settle
        /// on the interrupted-change page. `text` says what happened, empty for `lockout`.
        #[qsignal]
        fn apply_done(
            self: Pin<&mut ActivePreset>,
            id: &QString,
            key: &QString,
            names: &QString,
            unfinished: bool,
            text: &QString,
        );

        /// A save ended: `action` is `saveInto` or `saveAs`; `key` is empty when it was made, else
        /// `notFound`, `emptyName`, `invalidName`, `nameTaken` or `unwritable`. `text` says what happened.
        #[qsignal]
        fn saved(self: Pin<&mut ActivePreset>, action: &QString, key: &QString, text: &QString);

        /// A preset file was changed here: the preset list reads them again.
        #[qsignal]
        fn presets_changed(self: Pin<&mut ActivePreset>);

        /// Reads the presets again, after the list changed one: a deleted or damaged active preset
        /// is no longer shown as active.
        #[qinvokable]
        fn reload(self: Pin<&mut ActivePreset>);

        /// What applying the preset would do, from reads only; answered by `reviewDone`.
        #[qinvokable]
        fn review(self: Pin<&mut ActivePreset>, id: &QString);

        /// Moves the live policy to the preset; `confirmed`: the user saw the lock-out. Answered by
        /// `applyDone`.
        #[qinvokable]
        fn apply(self: Pin<&mut ActivePreset>, id: &QString, confirmed: bool);

        /// Save into preset: the active preset's rules become the live ones.
        #[qinvokable]
        fn save_into_preset(self: Pin<&mut ActivePreset>);

        /// An unfinished change was settled: `finished` the change, else the old rules were put
        /// back. Finishing an apply makes its preset the active one.
        #[qinvokable]
        fn settled(self: Pin<&mut ActivePreset>, finished: bool);

        /// Makes a preset of the live rules, which becomes the active one.
        #[qinvokable]
        fn save_live_as(self: Pin<&mut ActivePreset>, name: &QString);
    }

    impl cxx_qt::Threading for ActivePreset {}
    impl cxx_qt::Initialize for ActivePreset {}
}

pub struct ActivePresetRust {
    active_id: QString,
    active_name: QString,
    status: QString,
    offer_save: bool,
    busy: bool,
    added: QString,
    removed: QString,
    moved: QString,
    added_count: i32,
    removed_count: i32,
    moved_count: i32,
    prompts: i32,
    lockout: QString,
    held_hub: QString,
    held_hub_count: i32,
    held_condition: QString,
    held_condition_count: i32,
    held_unapplicable: QString,
    held_unapplicable_count: i32,
    broad: QString,
    unreviewed: QString,
    tracker: Tracker,
    presets: Presets,
}

impl Default for ActivePresetRust {
    fn default() -> Self {
        let tracker = Tracker::new(File::<State>::open(state_path()));
        if let Some(problem) = tracker.problem() {
            log::warn!("state file: {}: {}", problem.key(), problem.detail());
        }
        Self {
            active_id: QString::default(),
            active_name: QString::default(),
            status: QString::from("none"),
            offer_save: false,
            busy: false,
            added: QString::default(),
            removed: QString::default(),
            moved: QString::default(),
            added_count: 0,
            removed_count: 0,
            moved_count: 0,
            prompts: 0,
            lockout: QString::default(),
            held_hub: QString::default(),
            held_hub_count: 0,
            held_condition: QString::default(),
            held_condition_count: 0,
            held_unapplicable: QString::default(),
            held_unapplicable_count: 0,
            broad: QString::from("[]"),
            unreviewed: QString::default(),
            tracker,
            presets: saved::open(),
        }
    }
}

/// The words of a failure, empty when it has none (a lock-out has a warning of its own).
fn shown(message: Option<Message>) -> String {
    message.map_or_else(String::new, |m| words::show(&m))
}

fn count(value: usize) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

fn lines(items: &[String]) -> QString {
    QString::from(items.join("\n").as_str())
}

fn store() -> Result<Store, Failure> {
    Store::in_state_home(std::env::var_os("XDG_STATE_HOME"), std::env::var_os("HOME")).ok_or_else(
        || {
            Failure::Change(first_run::Failure::Journal(
                "no state directory: XDG_STATE_HOME and HOME are unset".to_owned(),
            ))
        },
    )
}

/// Runs `job` on its own thread; `false` when the thread could not start.
fn spawn(name: &str, job: impl FnOnce() + Send + 'static) -> bool {
    match thread::Builder::new().name(name.to_owned()).spawn(job) {
        Ok(_) => true,
        Err(error) => {
            log::error!("cannot start the {name} thread: {error}");
            false
        }
    }
}

/// The copy of the preset `id` that is reviewed and applied: with the helper's store the saved
/// one, so a draft is never applied (ADR 0020); else the file. The key for the QML and what to tell when there
/// is none.
fn applied_copy(presets: &Presets, id: &str) -> Result<Preset, (&'static str, Message)> {
    if let Some(preset) = presets.saved_copy(id) {
        return Ok(preset.clone());
    }
    Err(if presets.get(id).is_some() {
        ("notSaved", Message::ApplyNotSaved)
    } else {
        ("notFound", Message::PresetGone)
    })
}

/// How the helper is asked: a saved preset by its id, which it reads from its store itself, or
/// rules it is sent.
fn via(stored: bool, preset: &Preset) -> Via<'_> {
    if stored {
        Via::Preset(preset.id())
    } else {
        Via::Rules(preset.name())
    }
}

impl ffi::ActivePreset {
    /// Shows the active preset and its status as they are now.
    fn show(mut self: Pin<&mut Self>) {
        let rust = self.rust();
        let id = rust
            .tracker
            .shown(&rust.presets)
            .unwrap_or_default()
            .to_owned();
        let name = rust
            .presets
            .get(&id)
            .map_or_else(String::new, |p| p.name().to_owned());
        let status = rust.tracker.status(&rust.presets);
        let offer = rust.tracker.offers_save(&rust.presets);
        let unreviewed = lines(rust.tracker.unreviewed());
        self.as_mut().set_active_id(QString::from(id.as_str()));
        self.as_mut().set_active_name(QString::from(name.as_str()));
        self.as_mut().set_status(QString::from(status.key()));
        self.as_mut().set_offer_save(offer);
        self.set_unreviewed(unreviewed);
    }

    /// Drops the marks of presets that are gone, then shows.
    fn checked(mut self: Pin<&mut Self>) {
        let rust = self.as_mut().rust_mut();
        let rust = rust.get_mut();
        if let Err(problem) = rust.tracker.check(&rust.presets) {
            log::warn!("the presets' marks not saved: {}", problem.key());
        }
        self.show();
    }

    fn heard(mut self: Pin<&mut Self>, live: Option<Vec<RuleLine>>) {
        let rust = self.as_mut().rust_mut();
        let rust = rust.get_mut();
        let heard = rust.tracker.listed(live, &mut rust.presets);
        match heard {
            Heard::Nothing => {}
            Heard::Absorbed => {
                log::info!("the rule Allow always added went into the active preset");
                self.as_mut().presets_changed();
            }
            Heard::NotAbsorbed(error) => {
                log::warn!(
                    "the active preset did not take the new rule: {}",
                    error.key()
                );
            }
        }
        self.show();
    }

    fn reload(mut self: Pin<&mut Self>) {
        self.as_mut().rust_mut().presets = saved::open();
        self.checked();
    }

    fn review(mut self: Pin<&mut Self>, id: &QString) {
        if *self.busy() {
            return;
        }
        let id = id.to_string();
        let preset = match applied_copy(&self.rust().presets, &id) {
            Ok(preset) => preset,
            Err((key, message)) => {
                self.review_done(
                    &QString::from(id.as_str()),
                    &QString::from(key),
                    &QString::from(words::show(&message).as_str()),
                );
                return;
            }
        };
        self.as_mut().set_busy(true);
        let gui = self.qt_thread();
        let started = spawn("usbguard-preset-review", move || {
            let result = futures_executor::block_on(async {
                let bus = SystemBus::new();
                let daemon = first_run::open(&bus).await.map_err(Failure::Change)?;
                let helper = bus.helper().await.is_some();
                active::review(&daemon, &preset, bus.other_inputs(), helper).await
            });
            gui.queue(move |object| object.got_review(&id, result)).ok();
        });
        if !started {
            self.set_busy(false);
        }
    }

    fn got_review(mut self: Pin<&mut Self>, id: &str, result: Result<Review, Failure>) {
        self.as_mut().set_busy(false);
        let (key, text) = match result {
            Ok(review) => {
                let diff = &review.diff;
                self.as_mut().set_added(lines(&diff.added));
                self.as_mut().set_removed(lines(&diff.removed));
                self.as_mut().set_moved(lines(&diff.moved));
                self.as_mut().set_added_count(count(diff.added.len()));
                self.as_mut().set_removed_count(count(diff.removed.len()));
                self.as_mut().set_moved_count(count(diff.moved.len()));
                self.as_mut().set_prompts(count(review.prompts));
                self.as_mut()
                    .set_broad(QString::from(broad_json(&review.broad).as_str()));
                self.as_mut()
                    .set_lockout(lines(&review.lockout.unwrap_or_default()));
                let held = &review.held_back;
                self.as_mut().set_held_hub(lines(&held.hub));
                self.as_mut().set_held_hub_count(count(held.hub.len()));
                self.as_mut().set_held_condition(lines(&held.condition));
                self.as_mut()
                    .set_held_condition_count(count(held.condition.len()));
                self.as_mut()
                    .set_held_unapplicable(lines(&held.unapplicable));
                self.as_mut()
                    .set_held_unapplicable_count(count(held.unapplicable.len()));
                ("ok", String::new())
            }
            Err(failure) => {
                log::warn!("presets: review failed: {}", failure.key());
                (failure.key(), shown(Message::review_failure(&failure)))
            }
        };
        self.review_done(
            &QString::from(id),
            &QString::from(key),
            &QString::from(text.as_str()),
        );
    }

    fn apply(mut self: Pin<&mut Self>, id: &QString, confirmed: bool) {
        if *self.busy() {
            return;
        }
        let id = id.to_string();
        let preset = match applied_copy(&self.rust().presets, &id) {
            Ok(preset) => preset,
            Err((key, message)) => {
                self.apply_done(
                    &QString::from(id.as_str()),
                    &QString::from(key),
                    &QString::default(),
                    false,
                    &QString::from(words::show(&message).as_str()),
                );
                return;
            }
        };
        let stored = self.rust().presets.has_store();
        if let Err(problem) = self.as_mut().rust_mut().tracker.applying(&id) {
            log::warn!("the preset being applied is not noted: {}", problem.key());
        }
        self.as_mut().set_busy(true);
        let gui = self.qt_thread();
        let started = spawn("usbguard-preset-apply", move || {
            let result = futures_executor::block_on(async {
                let store = store()?;
                let bus = SystemBus::new();
                let daemon = first_run::open(&bus).await.map_err(Failure::Change)?;
                let helper = bus.helper().await;
                active::apply(
                    &daemon,
                    &store,
                    bus.other_inputs(),
                    (helper.as_ref(), via(stored, &preset)),
                    &preset,
                    confirmed,
                )
                .await
            });
            gui.queue(move |object| object.got_applied(&id, &result))
                .ok();
        });
        if !started {
            self.set_busy(false);
        }
    }

    fn got_applied(mut self: Pin<&mut Self>, id: &str, result: &Result<Outcome, Failure>) {
        self.as_mut().set_busy(false);
        if let Err(problem) = self.as_mut().rust_mut().tracker.applied(id, result) {
            log::warn!("the apply's note not saved: {}", problem.key());
        }
        if result.is_ok() {
            // the Helper made the preset active when the apply went through it
            helper::ask(Ask::Read);
        }
        let (key, text, names, unfinished) = match result {
            Ok(outcome) => {
                log::info!(
                    "preset applied: {} rules added, {} removed, {} devices changed",
                    outcome.appended,
                    outcome.removed,
                    outcome.devices_updated
                );
                let preset = self
                    .rust()
                    .presets
                    .get(id)
                    .map_or_else(String::new, |p| p.name().to_owned());
                (
                    "done",
                    words::show(&Message::Applied { preset }),
                    String::new(),
                    false,
                )
            }
            Err(failure) => {
                log::warn!("applying a preset failed: {}", failure.key());
                (
                    failure.key(),
                    shown(Message::apply_failure(failure)),
                    failure.names().join("\n"),
                    failure.unfinished(),
                )
            }
        };
        self.as_mut().show();
        self.apply_done(
            &QString::from(id),
            &QString::from(key),
            &QString::from(names.as_str()),
            unfinished,
            &QString::from(text.as_str()),
        );
    }

    fn settled(mut self: Pin<&mut Self>, finished: bool) {
        let resolution = if finished {
            Resolution::FinishTarget
        } else {
            Resolution::RestoreOld
        };
        match self.as_mut().rust_mut().tracker.settled(resolution, true) {
            Ok(Some(id)) => helper::ask(Ask::SetActivePreset(id)),
            Ok(None) => {}
            Err(problem) => log::warn!("the apply's note not saved: {}", problem.key()),
        }
        self.show();
    }

    fn save_into_preset(mut self: Pin<&mut Self>) {
        let name = self.active_name().to_string();
        let rust = self.as_mut().rust_mut();
        let rust = rust.get_mut();
        let result = rust.tracker.save_into(&mut rust.presets).map(|()| name);
        self.as_mut().finish_save("saveInto", &result);
    }

    fn save_live_as(mut self: Pin<&mut Self>, name: &QString) {
        let rust = self.as_mut().rust_mut();
        let rust = rust.get_mut();
        let Some(text) = rust.tracker.live_text() else {
            self.finish_save("saveAs", &Err(usbguard_gui_core::presets::Error::NotFound));
            return;
        };
        let result = rust.presets.create(&name.to_string(), &text).map(|id| {
            if rust.tracker.adopt(&rust.presets, &id) {
                // with the Helper's store the new preset is a draft until it is saved
                helper::adopt_when_saved(id.clone());
                helper::ask(Ask::SetActivePreset(id.clone()));
            }
            rust.presets
                .get(&id)
                .map_or_else(String::new, |p| p.name().to_owned())
        });
        self.finish_save("saveAs", &result);
    }

    /// Tells the page how a save ended; `result` holds the name of the preset that now holds the rules.
    fn finish_save(
        mut self: Pin<&mut Self>,
        action: &str,
        result: &Result<String, usbguard_gui_core::presets::Error>,
    ) {
        let (key, text) = match result {
            Ok(preset) => {
                let preset = preset.clone();
                let message = if action == "saveInto" {
                    Message::PresetSavedInto { preset }
                } else {
                    Message::PresetSavedAsActive { preset }
                };
                ("", words::show(&message))
            }
            Err(error) => {
                log::warn!("presets: {action}: {}", error.key());
                (error.key(), words::show(&Message::library_error(error)))
            }
        };
        if result.is_ok() {
            self.as_mut().presets_changed();
        }
        self.as_mut().show();
        self.saved(
            &QString::from(action),
            &QString::from(key),
            &QString::from(text.as_str()),
        );
    }
}

impl cxx_qt::Initialize for ffi::ActivePreset {
    fn initialize(self: Pin<&mut Self>) {
        *LINK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(self.qt_thread());
        self.checked();
        // a state read before this object was linked did not reach it
        helper::ask(Ask::Read);
    }
}
