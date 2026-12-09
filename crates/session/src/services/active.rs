//! The active preset (#23, ADR 0025): which saved preset the Helper says the live policy was last
//! moved to, whether the live policy still equals it, and applying a preset. Everything it decides
//! is `usbguard_gui_core::active`'s; the live rules and the Helper's state come from the session's
//! events, and a review or an apply runs as a job. Without a Helper that answers `ReadState` there
//! is no active preset, and nothing that hangs on one is offered.

use std::path::PathBuf;
use std::sync::Arc;

use usbguard_gui_core::active::{Failure, Heard, Review, Status, Tracker};
use usbguard_gui_core::apply::{Outcome, Resolution};
use usbguard_gui_core::first_run;
use usbguard_gui_core::presets::{self, Preset, Presets};
use usbguard_gui_core::protect::HelperState;
use usbguard_gui_core::store::File;
use usbguard_gui_core::text::Message;

use super::{Answer, PresetsEvent, Problem, Services, no_journal};
use crate::ports_view::TemplatePreset;
use crate::{Event, Rules, run};

/// The active preset as the frontend shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActiveView {
    /// The active preset's id, when there is one and it can be read.
    pub id: Option<String>,
    /// Its name, empty when there is none.
    pub name: String,
    pub status: Status,
    /// A review or an apply runs.
    pub busy: bool,
}

/// What the services thread keeps of the active preset.
pub(super) struct Active {
    pub(super) tracker: Tracker,
    pub(super) busy: bool,
    shown: Option<ActiveView>,
    /// The active preset as the session thread was last told of it, for the ports' templates.
    told: Option<TemplatePreset>,
    /// The Helper's first `ReadState` was answered, by a state or by none: until then it is not known
    /// whether there is a Helper to keep an active preset.
    heard: bool,
    /// The name the live rules are saved under once the Helper has answered.
    save_as_waiting: Option<String>,
}

impl Active {
    pub(super) fn new(state_file: Option<PathBuf>) -> Self {
        let tracker = Tracker::new(File::open(state_file));
        if let Some(problem) = tracker.problem() {
            log::warn!("state file: {}: {}", problem.key(), problem.detail());
        }
        Self {
            tracker,
            busy: false,
            shown: None,
            told: None,
            heard: false,
            save_as_waiting: None,
        }
    }
}

/// The copy of the preset `id` that is reviewed and applied: with the Helper's store the saved
/// one, so a draft is never applied (ADR 0020); else the file. Why not and what to tell when there
/// is none.
fn applied_copy(presets: &Presets, id: &str) -> Result<Preset, (Problem, Message)> {
    if let Some(preset) = presets.saved_copy(id) {
        return Ok(preset.clone());
    }
    Err(if presets.get(id).is_some() {
        (Problem::NotSaved, Message::ApplyNotSaved)
    } else {
        (Problem::NotFound, Message::PresetGone)
    })
}

impl Services {
    /// Sends the active preset when anything of it changed, and the presets when it changed what their
    /// view says of them.
    pub(super) fn show_active(&mut self) {
        self.refresh_library();
        self.tell_ports();
        let view = {
            let presets = &self.library.presets;
            let tracker = &self.active.tracker;
            let id = tracker.shown(presets).map(str::to_owned);
            let name = id
                .as_deref()
                .and_then(|id| presets.get(id))
                .map_or_else(String::new, |p| p.name().to_owned());
            ActiveView {
                id,
                name,
                status: tracker.status(presets),
                busy: self.active.busy,
            }
        };
        if self.active.shown.as_ref() == Some(&view) {
            return;
        }
        self.active.shown = Some(view.clone());
        self.emit(Event::Presets(PresetsEvent::Active(view)));
    }

    /// Tells the session thread of the active preset when its name or its rules changed: the ports show the
    /// template each has in it (#344).
    fn tell_ports(&mut self) {
        let presets = &self.library.presets;
        let now = self
            .active
            .tracker
            .shown(presets)
            .and_then(|id| presets.get(id))
            .map(|preset| TemplatePreset {
                name: preset.name().to_owned(),
                document: preset.document().clone(),
            });
        if self.active.told != now {
            self.active.told.clone_from(&now);
            self.ask(run::Input::TemplatePreset(now));
        }
    }

    /// Reads the presets' marks again, as an import or a delete changes them, and drops those of presets
    /// that are gone.
    pub(super) fn check_marks(&mut self) {
        if let Err(problem) = self.active.tracker.check(&self.library.presets) {
            log::warn!("the presets' marks not saved: {}", problem.key());
        }
    }

    /// After a panic on the services thread: no review or apply is waited for.
    pub(super) fn active_recover(&mut self) {
        self.active.busy = false;
    }

    /// The preset an unfinished apply was moving to, if one was left.
    pub(super) fn applying_id(&self) -> Option<&str> {
        self.active.tracker.applying_id()
    }

    fn set_active_busy(&mut self, busy: bool) {
        self.active.busy = busy;
        self.show_active();
    }

    /// A rule listing, or none: the rule an Allow always added may go into the active preset.
    pub(super) fn listed(&mut self, rules: Rules) {
        let live = match rules {
            Rules::Listed { lines, .. } => Some(lines),
            Rules::Failed(_) | Rules::Cleared => None,
        };
        match self.active.tracker.listed(live, &mut self.library.presets) {
            Heard::Nothing => {}
            Heard::Absorbed => {
                log::info!("the rule Allow always added went into the active preset");
                self.presets_changed();
            }
            Heard::NotAbsorbed(error) => {
                log::warn!(
                    "the active preset did not take the new rule: {}: {}",
                    error.key(),
                    error.detail()
                );
            }
        }
        self.show_active();
    }

    /// What the Helper's `ReadState` answered: without a Helper that answers there is no active
    /// preset.
    pub(super) fn helper_state(&mut self, state: Option<HelperState>) {
        let helper = state.is_some();
        let active = state.and_then(|state| state.active_preset);
        self.active.tracker.set_active(active, helper);
        self.active.heard = true;
        if let Some(name) = self.active.save_as_waiting.take() {
            self.save_live_as(&name);
        }
        self.show_active();
    }

    pub(super) fn allow_always_started(&mut self) {
        self.active
            .tracker
            .allow_always_started(&self.library.presets);
    }

    pub(super) fn allow_always_ended(&mut self, changed: bool) {
        self.active.tracker.allow_always_ended(changed);
    }

    pub(super) fn review(&mut self, id: String) {
        if self.active.busy {
            return;
        }
        if let Some(failure) = self.shut() {
            log::info!("presets: not reviewed: {}", failure.key());
            self.emit(Event::Presets(PresetsEvent::Reviewed {
                id,
                answer: Answer::failed(&failure, Message::review_failure(&failure)),
                review: None,
            }));
            return;
        }
        let preset = match applied_copy(&self.library.presets, &id) {
            Ok(preset) => preset,
            Err((problem, message)) => {
                self.emit(Event::Presets(PresetsEvent::Reviewed {
                    id,
                    answer: Answer::failed(problem, Some(message)),
                    review: None,
                }));
                return;
            }
        };
        self.set_active_busy(true);
        let jobs = Arc::clone(&self.jobs);
        let started = self.job(
            "usbguard-preset-review",
            move || jobs.review_preset(&preset),
            || Err(Failure::Change(super::first_run::stopped(false))),
            move |s, result| s.reviewed(id, result),
        );
        if !started {
            self.set_active_busy(false);
        }
    }

    fn reviewed(&mut self, id: String, result: Result<Review, Failure>) {
        self.set_active_busy(false);
        let (answer, review) = match result {
            Ok(review) => (Answer::done(None), Some(Box::new(review))),
            Err(failure) => {
                log::warn!(
                    "presets: review failed: {}: {}",
                    failure.key(),
                    failure.raw()
                );
                (
                    Answer::failed(&failure, Message::review_failure(&failure)),
                    None,
                )
            }
        };
        let asked = review.as_ref().map(|review| {
            let locked_out = review
                .lockout
                .as_ref()
                .is_some_and(|names| !names.is_empty());
            (review.prompts, locked_out)
        });
        self.emit(Event::Presets(PresetsEvent::Reviewed {
            id: id.clone(),
            answer,
            review,
        }));
        if let Some((prompts, locked_out)) = asked {
            self.ask_apply(id, prompts, locked_out);
        }
    }

    pub(super) fn apply(&mut self, id: String, confirmed: bool) {
        if self.active.busy {
            return;
        }
        if let Some(failure) = self.shut() {
            log::info!("presets: not applied: {}", failure.key());
            self.emit(Event::Presets(PresetsEvent::Applied {
                id,
                answer: Answer::failed(&failure, Message::apply_failure(&failure)),
                unfinished: false,
            }));
            return;
        }
        let preset = match applied_copy(&self.library.presets, &id) {
            Ok(preset) => preset,
            Err((problem, message)) => {
                self.emit(Event::Presets(PresetsEvent::Applied {
                    id,
                    answer: Answer::failed(problem, Some(message)),
                    unfinished: false,
                }));
                return;
            }
        };
        let Some(journal) = self.journal.clone() else {
            let failure = Failure::Change(first_run::Failure::Journal(no_journal()));
            self.applied(id, &Err(failure));
            return;
        };
        let stored = self.library.presets.has_store();
        if let Err(problem) = self.active.tracker.applying(&id) {
            log::warn!("the preset being applied is not noted: {}", problem.key());
        }
        self.set_active_busy(true);
        let jobs = Arc::clone(&self.jobs);
        let started = self.job(
            "usbguard-preset-apply",
            move || jobs.apply_preset(&journal, &preset, stored, confirmed),
            || Err(Failure::Change(super::first_run::stopped(true))),
            move |s, result| s.applied(id, &result),
        );
        if !started {
            self.set_active_busy(false);
        }
    }

    fn applied(&mut self, id: String, result: &Result<Outcome, Failure>) {
        self.active.busy = false;
        if let Err(problem) = self.active.tracker.applied(&id, result) {
            log::warn!("the apply's note not saved: {}", problem.key());
        }
        match result {
            // the Helper was not asked, as the live rules were the preset's already: name it
            Ok(outcome) if outcome.wrote_nothing() => {
                if let Some(id) = self.active.tracker.applied_unchanged(&id) {
                    self.ask(run::Input::SetActivePreset(id));
                }
            }
            // the Helper made the preset active when the apply went through it
            Ok(_) => self.ask(run::Input::ReadHelper),
            Err(_) => {}
        }
        let (answer, unfinished) = match result {
            Ok(outcome) => {
                log::info!(
                    "preset applied: {} rules added, {} removed, {} devices changed",
                    outcome.appended,
                    outcome.removed,
                    outcome.devices_updated
                );
                let preset = self.name_of(&id);
                (Answer::done(Some(Message::Applied { preset })), false)
            }
            Err(failure) => {
                log::warn!(
                    "applying a preset failed: {}: {}",
                    failure.key(),
                    failure.raw()
                );
                (
                    Answer::failed(failure, Message::apply_failure(failure)),
                    failure.unfinished(),
                )
            }
        };
        // a lock-out the user did not confirm: the review that follows carries the question
        let review_again = answer.problem == Some(Problem::Lockout);
        self.show_active();
        self.emit(Event::Presets(PresetsEvent::Applied {
            id: id.clone(),
            answer,
            unfinished,
        }));
        if unfinished {
            self.check_interrupted();
        }
        // the daemon says nothing when its rules change
        self.ask(run::Input::RefreshRules);
        if review_again {
            self.review(id);
        }
    }

    /// An unfinished change was settled the way `resolution` says: finishing an apply makes its
    /// preset the active one. `made_active`: the Helper did that itself, as the preset's apply, so
    /// its state is read again rather than told.
    pub(super) fn change_settled(&mut self, resolution: Resolution, made_active: bool) {
        match self.active.tracker.settled(resolution, true) {
            Ok(Some(_)) if made_active => self.ask(run::Input::ReadHelper),
            Ok(Some(id)) => self.ask(run::Input::SetActivePreset(id)),
            Ok(None) => {}
            Err(problem) => log::warn!("the apply's note not saved: {}", problem.key()),
        }
        self.show_active();
    }

    pub(super) fn save_into(&mut self) {
        let name = self
            .active
            .shown
            .as_ref()
            .map_or_else(String::new, |view| view.name.clone());
        let result = self
            .active
            .tracker
            .save_into(&mut self.library.presets)
            .map(|()| name);
        self.finish_save(true, false, result);
    }

    /// The live rules as a preset. Whether it becomes the active one hangs on the Helper, so a save asked
    /// for before the Helper's first answer waits for it ([`Services::helper_state`]).
    pub(super) fn save_live_as(&mut self, name: &str) {
        if !self.active.heard {
            self.active.save_as_waiting = Some(name.to_owned());
            return;
        }
        let Some(text) = self.active.tracker.live_text() else {
            self.finish_save(false, false, Err(presets::Error::NotFound));
            return;
        };
        let mut adopted = false;
        let result = match self.library.presets.create(name, &text) {
            Ok(id) => {
                if self.active.tracker.adopt(&self.library.presets, &id) {
                    adopted = true;
                    // with the Helper's store the new preset is a draft until it is saved
                    self.adopt_when_saved(id.clone());
                    self.ask(run::Input::SetActivePreset(id.clone()));
                }
                Ok(self.name_of(&id))
            }
            Err(error) => Err(error),
        };
        self.finish_save(false, adopted, result);
    }

    /// Tells how a save ended; `result` holds the name of the preset that now holds the rules, and
    /// `adopted` says whether a preset made of the live rules is the active one.
    fn finish_save(&mut self, into: bool, adopted: bool, result: Result<String, presets::Error>) {
        let answer = match result {
            Ok(preset) => {
                let message = if adopted {
                    Message::PresetSavedAsActive { preset }
                } else {
                    Message::PresetSavedInto { preset }
                };
                self.presets_changed();
                Answer::done(Some(message))
            }
            Err(error) => {
                log::warn!(
                    "presets: {}: {}: {}",
                    if into { "save into" } else { "save as" },
                    error.key(),
                    error.detail()
                );
                self.show_active();
                Answer::failed(&error, Some(Message::library_error(&error)))
            }
        };
        self.emit(Event::Presets(PresetsEvent::ActiveSaved { into, answer }));
    }
}
