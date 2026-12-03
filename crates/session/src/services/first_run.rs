//! The first run (#9, ADR 0015): the page the state calls for ([`Guide`]), listing the connected
//! devices to choose from while the policy is empty, writing the rules for the choice, and looking
//! for and settling a change an interrupted write left. Everything it decides is
//! `usbguard_gui_core::first_run`'s; each job runs on a thread of its own, one at a time, except
//! the review of the choice, which runs beside them and answers only for the latest choice.

use std::sync::Arc;

use usbguard_gui_core::apply::{Outcome, Resolution};
use usbguard_gui_core::connection::State;
use usbguard_gui_core::daemon::{DeviceHandle, Error};
use usbguard_gui_core::first_run::{Candidate, Failure, Interrupted, Review};
use usbguard_gui_core::text::Message;

use super::{Answer, Services, Turn, no_journal};
use crate::Event;

/// What the first run tells the frontend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FirstRunEvent {
    /// A job runs, other than the review of the choice.
    Busy(bool),
    /// The devices to choose from, each with whether it is chosen at first; none when they could
    /// not be listed (`answer.key` is `ok` when they were, else `notEmpty`, `denied`,
    /// `notRunning` or `error`).
    Loaded {
        answer: Answer,
        candidates: Vec<(Candidate, bool)>,
    },
    /// What the latest choice would write.
    Reviewed {
        answer: Answer,
        review: Option<Review>,
    },
    /// Writing the rules ended (`answer.key` is `done` when it did). `unfinished`: some writes
    /// went through and a journal is kept; `prompts`: the password prompts it took.
    Generated {
        answer: Answer,
        unfinished: bool,
        prompts: usize,
    },
    /// Looking for an interrupted change ended (`answer.key` is `ok` when it could look).
    Checked {
        answer: Answer,
        interrupted: Option<Interrupted>,
    },
    /// Settling an interrupted change ended (`answer.key` is `done` when it did); `names`: the
    /// devices that would stop working, for `lockout`.
    Settled { answer: Answer, names: Vec<String> },
}

/// The first-run page the state calls for, or none when the pages of the window apply.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Guide {
    #[default]
    None,
    NotInstalled,
    NotRunning,
    Incompatible,
    ReadsDenied,
    /// Connected, and the look for an interrupted change has not answered yet.
    Checking,
    /// A change was left unfinished, or its record cannot be read.
    Interrupted,
    /// The policy is empty: write a first one.
    Generate,
}

impl Guide {
    /// A stable name a frontend picks its page by; empty for none.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::None => "",
            Self::NotInstalled => "notInstalled",
            Self::NotRunning => "notRunning",
            Self::Incompatible => "incompatible",
            Self::ReadsDenied => "readsDenied",
            Self::Checking => "checking",
            Self::Interrupted => "interrupted",
            Self::Generate => "generate",
        }
    }
}

/// The connection, as far as the guide goes by it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Link {
    Connected,
    NotInstalled,
    NotRunning,
    Incompatible,
    ReadsDenied,
    Other,
}

impl Link {
    const fn of(state: &State) -> Self {
        match state {
            State::Connected { .. } => Self::Connected,
            State::NotInstalled => Self::NotInstalled,
            State::NotRunning => Self::NotRunning,
            State::Incompatible(_) => Self::Incompatible,
            State::ReadsDenied => Self::ReadsDenied,
            State::Connecting | State::Error(_) => Self::Other,
        }
    }
}

/// What the services thread keeps of the first run.
// why: each bool is a separate fact the guide goes by, not states of one thing
#[expect(
    clippy::struct_excessive_bools,
    reason = "each bool is a separate fact the guide goes by"
)]
#[derive(Default)]
pub(super) struct FirstRun {
    busy: bool,
    review: Turn,
    /// The latest choice to review.
    chosen: Vec<DeviceHandle>,
    /// A look for a journal was asked for while a job ran.
    check_wanted: bool,
    link: Option<Link>,
    policy_empty: bool,
    /// The look for an interrupted change answered since the connection last changed.
    known: bool,
    /// It found one.
    interrupted: bool,
    /// The record of one cannot be read.
    unreadable: bool,
    /// The user skipped writing a first policy while connected.
    skipped: bool,
    guide: Option<Guide>,
}

/// The failure of a job that stopped unexpectedly; `unfinished`: a write job, which may have left
/// a journal.
pub(super) fn stopped(unfinished: bool) -> Failure {
    Failure::Daemon {
        error: Error::Stopped,
        unfinished,
    }
}

impl Services {
    fn first_run(&self, event: FirstRunEvent) {
        self.emit(Event::FirstRun(event));
    }

    fn set_first_busy(&mut self, busy: bool) {
        if self.first.busy != busy {
            self.first.busy = busy;
            self.first_run(FirstRunEvent::Busy(busy));
        }
    }

    fn guide(&self) -> Guide {
        let first = &self.first;
        match first.link {
            Some(Link::NotInstalled) => Guide::NotInstalled,
            Some(Link::NotRunning) => Guide::NotRunning,
            Some(Link::Incompatible) => Guide::Incompatible,
            Some(Link::ReadsDenied) => Guide::ReadsDenied,
            Some(Link::Connected) if !first.known => Guide::Checking,
            Some(Link::Connected) if first.interrupted || first.unreadable => Guide::Interrupted,
            Some(Link::Connected) if first.policy_empty && !first.skipped => Guide::Generate,
            _ => Guide::None,
        }
    }

    /// Sends the page the state calls for when it changed.
    pub(super) fn show_guide(&mut self) {
        let guide = self.guide();
        if self.first.guide != Some(guide) {
            self.first.guide = Some(guide);
            self.emit(Event::Guide(guide));
        }
    }

    /// The connection changed: on connecting, look for an interrupted change.
    pub(super) fn connection(&mut self, state: &State) {
        let link = Link::of(state);
        if self.first.link == Some(link) {
            return;
        }
        self.first.link = Some(link);
        self.first.known = false;
        self.first.unreadable = false;
        if link == Link::Connected {
            self.check_interrupted();
        } else {
            self.first.skipped = false;
        }
        self.show_guide();
    }

    pub(super) fn policy_empty(&mut self, empty: bool) {
        self.first.policy_empty = empty;
        self.show_guide();
    }

    pub(super) fn skip(&mut self) {
        self.first.skipped = true;
        self.show_guide();
    }

    /// A job ended: idle again, and run the look for a journal that was asked for meanwhile.
    /// After a panic on the services thread: no first-run job is waited for.
    pub(super) fn first_run_recover(&mut self) {
        self.first.review = Turn::Idle;
        self.first.check_wanted = false;
        self.set_first_busy(false);
    }

    fn finish_first_job(&mut self) {
        self.set_first_busy(false);
        if self.first.check_wanted {
            self.first.check_wanted = false;
            self.check_interrupted();
        }
    }

    pub(super) fn load(&mut self) {
        if self.first.busy {
            return;
        }
        self.set_first_busy(true);
        let (jobs, ids) = (Arc::clone(&self.jobs), Arc::clone(&self.ids));
        let started = self.job(
            "usbguard-setup-load",
            move || jobs.candidates(&ids),
            || Err(stopped(false)),
            Self::loaded,
        );
        if !started {
            self.set_first_busy(false);
        }
    }

    fn loaded(&mut self, result: Result<Vec<Candidate>, Failure>) {
        self.finish_first_job();
        match result {
            Ok(found) => {
                log::info!("first run: {} devices to choose from", found.len());
                let candidates: Vec<(Candidate, bool)> = found
                    .into_iter()
                    .map(|candidate| {
                        let chosen = candidate.checked_by_default();
                        (candidate, chosen)
                    })
                    .collect();
                let chosen = candidates
                    .iter()
                    .filter(|(_, chosen)| *chosen)
                    .map(|(candidate, _)| candidate.row.handle)
                    .collect();
                self.first_run(FirstRunEvent::Loaded {
                    answer: Answer::new("ok", None),
                    candidates,
                });
                self.review_choice(chosen);
            }
            Err(failure) => {
                log::warn!(
                    "first run: listing failed: {}: {}",
                    failure.key(),
                    failure.raw()
                );
                self.first_run(FirstRunEvent::Loaded {
                    answer: Answer::new(
                        failure.key(),
                        Message::devices_not_listed_because(&failure),
                    ),
                    candidates: Vec::new(),
                });
            }
        }
    }

    /// Reviews what the choice now would write; a newer choice makes an older answer void.
    pub(super) fn review_choice(&mut self, chosen: Vec<DeviceHandle>) {
        self.first.chosen = chosen;
        if self.first.review != Turn::Idle {
            self.first.review = Turn::Again;
            return;
        }
        self.first.review = Turn::Running;
        let chosen = self.first.chosen.clone();
        let (jobs, ids) = (Arc::clone(&self.jobs), Arc::clone(&self.ids));
        let started = self.job(
            "usbguard-setup-review",
            move || jobs.review_choice(&ids, &chosen),
            || Err(stopped(false)),
            Self::choice_reviewed,
        );
        if !started {
            self.first.review = Turn::Idle;
        }
    }

    fn choice_reviewed(&mut self, result: Result<Review, Failure>) {
        let again = self.first.review == Turn::Again;
        self.first.review = Turn::Idle;
        if again {
            // the choice moved on while this ran: only the review of the latest one is shown
            let chosen = std::mem::take(&mut self.first.chosen);
            self.review_choice(chosen);
            return;
        }
        let (answer, review) = match result {
            Ok(review) => (Answer::new("ok", None), Some(review)),
            Err(failure) => {
                log::warn!(
                    "first run: review failed: {}: {}",
                    failure.key(),
                    failure.raw()
                );
                (
                    Answer::new(failure.key(), Message::devices_not_listed_because(&failure)),
                    None,
                )
            }
        };
        self.first_run(FirstRunEvent::Reviewed { answer, review });
    }

    pub(super) fn generate_policy(&mut self, chosen: Vec<DeviceHandle>, label: String) {
        if self.first.busy {
            return;
        }
        let Some(journal) = self.journal.clone() else {
            self.generated(Err(Failure::Journal(no_journal())));
            return;
        };
        self.set_first_busy(true);
        let (jobs, ids) = (Arc::clone(&self.jobs), Arc::clone(&self.ids));
        let started = self.job(
            "usbguard-setup-generate",
            move || jobs.generate(&ids, &journal, &label, &chosen),
            || Err(stopped(true)),
            Self::generated,
        );
        if !started {
            self.set_first_busy(false);
        }
    }

    fn generated(&mut self, result: Result<Outcome, Failure>) {
        self.finish_first_job();
        let (answer, unfinished, prompts) = match result {
            Ok(outcome) => {
                log::info!(
                    "first run: wrote {} rules, {} devices allowed",
                    outcome.appended,
                    outcome.devices_updated
                );
                (Answer::new("done", None), false, outcome.prompts)
            }
            Err(failure) => {
                log::warn!(
                    "first run: generating failed: {}: {}",
                    failure.key(),
                    failure.raw()
                );
                (
                    Answer::new(failure.key(), Message::write_failed_because(&failure)),
                    failure.unfinished(),
                    0,
                )
            }
        };
        self.first_run(FirstRunEvent::Generated {
            answer,
            unfinished,
            prompts,
        });
    }

    /// Looks for a journal an interrupted change left; after the job that runs, if one does, so it
    /// never reads a journal half way through a change.
    pub(super) fn check_interrupted(&mut self) {
        if self.first.busy {
            self.first.check_wanted = true;
            return;
        }
        let Some(journal) = self.journal.clone() else {
            self.interrupted_checked(Err(Failure::Journal(no_journal())));
            return;
        };
        self.set_first_busy(true);
        let (jobs, ids) = (Arc::clone(&self.jobs), Arc::clone(&self.ids));
        let started = self.job(
            "usbguard-setup-pending",
            move || jobs.interrupted(&ids, &journal),
            || Err(stopped(false)),
            Self::interrupted_checked,
        );
        if !started {
            self.set_first_busy(false);
        }
    }

    fn interrupted_checked(&mut self, result: Result<Option<Interrupted>, Failure>) {
        self.finish_first_job();
        self.first.known = true;
        let (answer, interrupted) = match result {
            Ok(left) => {
                if let Some(left) = &left {
                    log::info!("an interrupted rule change was found: {}", left.live_key());
                }
                self.first.interrupted = left.is_some();
                self.first.unreadable = false;
                (Answer::new("ok", None), left)
            }
            Err(failure) => {
                log::warn!(
                    "first run: looking for a journal failed: {}: {}",
                    failure.key(),
                    failure.raw()
                );
                self.first.interrupted = false;
                self.first.unreadable = matches!(failure, Failure::Journal(_));
                (
                    Answer::new(failure.key(), Message::journal_unreadable_because(&failure)),
                    None,
                )
            }
        };
        self.first_run(FirstRunEvent::Checked {
            answer,
            interrupted,
        });
        self.show_guide();
    }

    pub(super) fn settle(&mut self, restore: bool, confirmed: bool, label: String) {
        if self.first.busy {
            return;
        }
        let resolution = if restore {
            Resolution::RestoreOld
        } else {
            Resolution::FinishTarget
        };
        let Some(journal) = self.journal.clone() else {
            self.settled(resolution, false, Err(Failure::Journal(no_journal())));
            return;
        };
        // finishing an apply of a saved preset goes as that preset's apply, which names it in the
        // prompt and makes it active (ADR 0025)
        let preset = self
            .applying_id()
            .filter(|id| {
                resolution == Resolution::FinishTarget
                    && self.library.presets.has_store()
                    && self.library.presets.is_saved(id)
            })
            .map(str::to_owned);
        self.set_first_busy(true);
        let (jobs, ids) = (Arc::clone(&self.jobs), Arc::clone(&self.ids));
        let through_preset = preset.is_some();
        let started = self.job(
            "usbguard-setup-settle",
            move || {
                jobs.settle(
                    &ids,
                    &journal,
                    (&label, preset.as_deref(), resolution, confirmed),
                )
            },
            || Err(stopped(true)),
            move |s, result| s.settled(resolution, through_preset, result),
        );
        if !started {
            self.set_first_busy(false);
        }
    }

    /// `through_preset`: the change was finished as the preset's apply, so the Helper made it
    /// active when it wrote anything.
    fn settled(
        &mut self,
        resolution: Resolution,
        through_preset: bool,
        result: Result<Outcome, Failure>,
    ) {
        self.finish_first_job();
        match result {
            Ok(outcome) => {
                log::info!("the interrupted rule change was settled");
                // with nothing to write the Helper was not called, and is told the active preset
                self.change_settled(resolution, through_preset && !outcome.wrote_nothing());
                self.first_run(FirstRunEvent::Settled {
                    answer: Answer::new("done", None),
                    names: Vec::new(),
                });
            }
            Err(failure) => {
                log::warn!("settling failed: {}: {}", failure.key(), failure.raw());
                let names = match &failure {
                    Failure::Lockout(names) => names.clone(),
                    _ => Vec::new(),
                };
                self.first_run(FirstRunEvent::Settled {
                    answer: Answer::new(failure.key(), Message::settle_failed_because(&failure)),
                    names,
                });
            }
        }
    }
}
