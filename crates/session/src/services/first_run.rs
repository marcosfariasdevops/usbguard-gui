//! The first run (#9, ADR 0015): the page the state calls for ([`Guide`]), listing the connected
//! devices to choose from while the policy is empty, writing the rules for the choice, and looking
//! for and settling a change an interrupted write left. Everything it decides is
//! `usbguard_gui_core::first_run`'s; each job runs on a thread of its own, one at a time, except
//! the review of the choice, which runs beside them and answers only for the latest choice.

use std::sync::Arc;

use usbguard_gui_core::apply::{Outcome, Resolution};
use usbguard_gui_core::connection::State;
use usbguard_gui_core::daemon::{DeviceHandle, Error};
use usbguard_gui_core::first_run::{Candidate, Explained, Failure, Interrupted, Review, Work};
use usbguard_gui_core::text::Message;

use super::{Answer, Problem, Services, Turn, no_journal};
use crate::{Event, Section, run};

/// What the session does by itself once a first-run job has answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Next {
    Nothing,
    /// Connect again: the rules are listed and the guide goes by them.
    Reconnect,
    /// Look for the record of an interrupted change.
    Check,
    /// Both, after a change was settled.
    CheckAndReconnect,
}

/// The label `ApplyRules` takes with a change of the first run's pages. Not shown: the Helper's
/// password prompt says "rules that are not a saved preset" whatever the caller calls them
/// (ADR 0020), so it is one fixed word of the app's, in no catalog.
const LABEL: &str = "usbguard-gui";

/// What follows a failure to list the devices or to review the choice.
pub(super) const fn after_listing(failure: &Failure) -> Next {
    match failure {
        // someone else made a policy meanwhile
        Failure::NotEmpty => Next::Reconnect,
        _ => Next::Nothing,
    }
}

/// What follows writing the first policy, with whether what the answer tells is a warning.
pub(super) const fn after_generating(problem: Option<Problem>, unfinished: bool) -> (Next, bool) {
    match problem {
        None | Some(Problem::NotEmpty) => (Next::Reconnect, false),
        Some(Problem::Pending) => (Next::Check, false),
        Some(Problem::Lockout | Problem::NothingChosen) => (Next::Nothing, true),
        // the page of the interrupted change says what is left
        Some(_) if unfinished => (Next::Check, true),
        Some(_) => (Next::Nothing, false),
    }
}

/// What follows settling an interrupted change.
pub(super) const fn after_settling(problem: Option<Problem>) -> Next {
    match problem {
        None => Next::CheckAndReconnect,
        // a refused password prompt may have left the change where it was, or not
        Some(Problem::Denied) => Next::Check,
        Some(_) => Next::Nothing,
    }
}

/// What the session does by itself when a frontend says its window shows a section.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Shown {
    Nothing,
    /// The first run's page covers the section: the devices to choose from are listed again.
    ListCandidates,
    /// The Rules page itself shows: the daemon says nothing when its rules change.
    ListRules,
}

/// What follows `section` being shown while the state calls for `guide`; `last` is the section
/// shown before it, if a frontend said one. The first run's devices are listed again only when its
/// page comes up, not when the section shown before was under it too: a listing unticks what the
/// user ticked.
pub(super) const fn after_showing(guide: Guide, last: Option<Section>, section: Section) -> Shown {
    match (guide.over(section), section) {
        (Guide::Generate, _) => match last {
            Some(last) if matches!(guide.over(last), Guide::Generate) => Shown::Nothing,
            _ => Shown::ListCandidates,
        },
        (Guide::None, Section::Rules) => Shown::ListRules,
        _ => Shown::Nothing,
    }
}

/// The first-run job that runs, as far as a listing asked for meanwhile goes by it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Running {
    Listing,
    Generating,
    /// A look for an interrupted change, or settling one.
    #[default]
    Other,
}

/// Whether a listing asked for while `running` runs is made once that ends. Not behind a listing,
/// whose answer is as fresh, nor behind writing the policy: the page then leaves, or says why not
/// with the ticks as the user left them.
pub(super) const fn listed_after(running: Running) -> bool {
    matches!(running, Running::Other)
}

/// What the first run tells the frontend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FirstRunEvent {
    /// What of the first run runs, other than the review of the choice: none, a job, or writing the rules from
    /// the moment [`crate::Session::generate_policy`] starts it until [`FirstRunEvent::Generated`], which the page
    /// goes by ([`usbguard_gui_core::first_run::Offer::of`]).
    Busy(Work),
    /// The devices to choose from, each with whether it is chosen at first; none when they could
    /// not be listed. The session lists them by itself when the guide comes to
    /// [`Guide::Generate`], and again when a frontend says a section that page covers is shown
    /// ([`crate::Session::section_shown`]). When the daemon has rules by now ([`Problem::NotEmpty`]) the session
    /// connects again by itself, which lists them and takes the guide off the page.
    Loaded {
        answer: Answer,
        candidates: Vec<(Candidate, bool)>,
    },
    /// What the latest choice would write; [`Problem::NotEmpty`] is followed as for `Loaded`.
    Reviewed {
        answer: Answer,
        review: Option<Review>,
    },
    /// Writing the rules ended. The session takes the next step by itself: it connects again
    /// once the rules are written (or the daemon turned out to have some), and looks for the
    /// record of an interrupted change when one is in the way or this change left one, so the
    /// guide moves on. The answer has a message only when there is something to tell on this
    /// page ([`Message::write_failed_because`]), told as a warning ([`Answer::tone`]) when the user
    /// can put it right or the change is settled on the page that follows, else as a failure.
    /// `unfinished`: some writes went through and a journal is kept; `prompts`: the password
    /// prompts it took.
    Generated {
        answer: Answer,
        unfinished: bool,
        prompts: usize,
    },
    /// Looking for an interrupted change ended.
    Checked {
        answer: Answer,
        interrupted: Option<Interrupted>,
    },
    /// Settling an interrupted change ended. After [`Problem::Lockout`] the session asks
    /// [`crate::Asking::Settle`]'s question and holds the way out for the answer. Once it is
    /// settled the session looks for the record again and connects again by itself, so the guide
    /// moves on; after a password prompt that was refused it looks again at what is left.
    Settled { answer: Answer },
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
    /// The state of the connection the page explains, whose words and commands are core's
    /// ([`Explained::content`]); `None` for a page of another shape.
    #[must_use]
    pub const fn explained(self) -> Option<Explained> {
        match self {
            Self::NotInstalled => Some(Explained::NotInstalled),
            Self::NotRunning => Some(Explained::NotRunning),
            Self::Incompatible => Some(Explained::Incompatible),
            Self::ReadsDenied => Some(Explained::ReadsDenied),
            Self::None | Self::Checking | Self::Interrupted | Self::Generate => None,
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
    /// The devices to choose from were asked for while a job ran.
    load_wanted: bool,
    /// A way out of an interrupted change was asked for while a job ran: `(restore, confirmed)`.
    settle_wanted: Option<(bool, bool)>,
    /// The rules for a choice were asked for while a job ran.
    generate_wanted: Option<Vec<DeviceHandle>>,
    /// What the job that runs is, while `busy`.
    running: Running,
    /// The section a frontend last said its window shows.
    shown: Option<Section>,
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

    /// Takes the step that follows an answer, after the answer was sent.
    pub(super) fn follow(&mut self, next: Next) {
        match next {
            Next::Nothing => {}
            Next::Reconnect => self.ask(run::Input::Retry),
            Next::Check => self.check_interrupted(),
            Next::CheckAndReconnect => {
                self.check_interrupted();
                self.ask(run::Input::Retry);
            }
        }
    }

    fn set_first_busy(&mut self, busy: bool) {
        if !busy {
            self.first.running = Running::Other;
        }
        if self.first.busy != busy {
            self.first.busy = busy;
            let work = match (busy, self.first.running) {
                (false, _) => Work::Idle,
                (true, Running::Generating) => Work::Writing,
                (true, _) => Work::Busy,
            };
            self.first_run(FirstRunEvent::Busy(work));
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

    /// Sends the page the state calls for when it changed; the page to write a first policy
    /// comes with the devices to choose from, which are listed now.
    pub(super) fn show_guide(&mut self) {
        let guide = self.guide();
        if self.first.guide != Some(guide) {
            self.first.guide = Some(guide);
            self.emit(Event::Guide(guide));
            self.withdraw_gone(Some(guide), None);
            if guide != Guide::Generate {
                // the choice belonged to the page that left
                self.first.generate_wanted = None;
            }
            if guide == Guide::Generate {
                self.load();
            }
        }
    }

    /// A frontend's window shows `section`: what its page needs is done ([`after_showing`]).
    pub(super) fn section_shown(&mut self, section: Section) {
        let last = self.first.shown.replace(section);
        match after_showing(self.guide(), last, section) {
            Shown::Nothing => {}
            Shown::ListCandidates => self.load(),
            Shown::ListRules => self.ask(run::Input::RefreshRules),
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
        self.first.load_wanted = false;
        self.first.settle_wanted = None;
        self.first.generate_wanted = None;
        self.set_first_busy(false);
    }

    /// A job ended: idle again, and the look or listing asked for meanwhile runs.
    fn job_ended(&mut self) {
        self.set_first_busy(false);
        if self.first.check_wanted {
            self.first.check_wanted = false;
            self.check_interrupted();
        } else if self.first.load_wanted {
            self.first.load_wanted = false;
            // the page may have left meanwhile
            if self.guide() == Guide::Generate {
                self.load();
            }
        }
    }

    /// Once a job's answer was told, so the guide is the one it left: what the user asked for while a
    /// job ran, if its page still shows; else it is dropped.
    fn next_first_job(&mut self) {
        if self.first.busy {
            return;
        }
        // a way out belongs to the interrupted change's page, the rules to the first policy's
        if let Some((restore, confirmed)) = self.first.settle_wanted.take()
            && self.guide() == Guide::Interrupted
        {
            self.settle(restore, confirmed);
        }
        if self.first.busy {
            return;
        }
        if let Some(chosen) = self.first.generate_wanted.take()
            && self.guide() == Guide::Generate
        {
            self.generate_policy(chosen);
        }
    }

    /// Lists the connected devices to choose from, while the policy is empty; after the job that
    /// runs, if one does and a listing still has a point after it ([`listed_after`]).
    pub(super) fn load(&mut self) {
        if self.first.busy {
            self.first.load_wanted |= listed_after(self.first.running);
            return;
        }
        self.first.load_wanted = false;
        self.first.running = Running::Listing;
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
        self.job_ended();
        self.loaded_answered(result);
        self.next_first_job();
    }

    fn loaded_answered(&mut self, result: Result<Vec<Candidate>, Failure>) {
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
                    answer: Answer::done(None),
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
                    answer: Answer::failed(&failure, Message::devices_not_listed_because(&failure)),
                    candidates: Vec::new(),
                });
                self.follow(after_listing(&failure));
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
        let (answer, review, next) = match result {
            Ok(review) => (Answer::done(None), Some(review), Next::Nothing),
            Err(failure) => {
                log::warn!(
                    "first run: review failed: {}: {}",
                    failure.key(),
                    failure.raw()
                );
                (
                    Answer::failed(&failure, Message::devices_not_listed_because(&failure)),
                    None,
                    after_listing(&failure),
                )
            }
        };
        self.first_run(FirstRunEvent::Reviewed { answer, review });
        self.follow(next);
    }

    pub(super) fn generate_policy(&mut self, chosen: Vec<DeviceHandle>) {
        if self.first.busy {
            self.first.generate_wanted = Some(chosen);
            return;
        }
        let Some(journal) = self.journal.clone() else {
            self.generated(Err(Failure::Journal(no_journal())));
            return;
        };
        self.first.running = Running::Generating;
        self.set_first_busy(true);
        let (jobs, ids) = (Arc::clone(&self.jobs), Arc::clone(&self.ids));
        let started = self.job(
            "usbguard-setup-generate",
            move || jobs.generate(&ids, &journal, LABEL, &chosen),
            || Err(stopped(true)),
            Self::generated,
        );
        if !started {
            self.set_first_busy(false);
        }
    }

    fn generated(&mut self, result: Result<Outcome, Failure>) {
        self.job_ended();
        self.generated_answered(result);
        self.next_first_job();
    }

    fn generated_answered(&mut self, result: Result<Outcome, Failure>) {
        let (answer, unfinished, prompts) = match result {
            Ok(outcome) => {
                log::info!(
                    "first run: wrote {} rules, {} devices allowed",
                    outcome.appended,
                    outcome.devices_updated
                );
                (Answer::done(None), false, outcome.prompts)
            }
            Err(failure) => {
                log::warn!(
                    "first run: generating failed: {}: {}",
                    failure.key(),
                    failure.raw()
                );
                (
                    Answer::failed(&failure, Message::write_failed_because(&failure)),
                    failure.unfinished(),
                    0,
                )
            }
        };
        let (next, warning) = after_generating(answer.problem, unfinished);
        let answer = if warning { answer.warning() } else { answer };
        self.first_run(FirstRunEvent::Generated {
            answer,
            unfinished,
            prompts,
        });
        self.follow(next);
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
        self.job_ended();
        self.interrupted_checked_answered(result);
        self.next_first_job();
    }

    fn interrupted_checked_answered(&mut self, result: Result<Option<Interrupted>, Failure>) {
        self.first.known = true;
        let (answer, interrupted) = match result {
            Ok(left) => {
                if let Some(left) = &left {
                    log::info!("an interrupted rule change was found: {:?}", left.live);
                }
                self.first.interrupted = left.is_some();
                self.first.unreadable = false;
                (Answer::done(None), left)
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
                    Answer::failed(&failure, Message::journal_unreadable_because(&failure)),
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

    /// Settles the interrupted change; after the job that runs, if one does, so the way out the user
    /// chose is never dropped.
    pub(super) fn settle(&mut self, restore: bool, confirmed: bool) {
        if self.first.busy {
            self.first.settle_wanted = Some((restore, confirmed));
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
                    (LABEL, preset.as_deref(), resolution, confirmed),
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
        self.job_ended();
        self.settled_answered(resolution, through_preset, result);
        self.next_first_job();
    }

    fn settled_answered(
        &mut self,
        resolution: Resolution,
        through_preset: bool,
        result: Result<Outcome, Failure>,
    ) {
        let (answer, lockout) = match result {
            Ok(outcome) => {
                log::info!("the interrupted rule change was settled");
                // with nothing to write the Helper was not called, and is told the active preset
                self.change_settled(resolution, through_preset && !outcome.wrote_nothing());
                (Answer::done(None), None)
            }
            Err(failure) => {
                log::warn!("settling failed: {}: {}", failure.key(), failure.raw());
                let lockout = match &failure {
                    Failure::Lockout(names) => Some(names.clone()),
                    _ => None,
                };
                (
                    Answer::failed(&failure, Message::settle_failed_because(&failure)),
                    lockout,
                )
            }
        };
        let next = after_settling(answer.problem);
        self.first_run(FirstRunEvent::Settled { answer });
        if let Some(names) = lockout {
            self.ask_settle(resolution == Resolution::RestoreOld, &names);
        }
        self.follow(next);
    }
}
