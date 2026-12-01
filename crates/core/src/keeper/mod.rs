//! Paused ends on its own (#13): the app's side of it, with no Qt and no clock of its own.
//!
//! The [`Keeper`] watches what [`connection`](crate::connection) reports, keeps the [`Hold`] in the
//! state file (ADR 0009) and asks the loop for the unattended change that turns protection back on
//! (ADR 0007) when the hold is [`due`]. Whoever drives it calls [`Keeper::hear`] with every
//! update and [`Keeper::tick`] now and then, both with the time in seconds since the epoch, and
//! shows what comes back as [`Notice`]s. The daemon forgets nothing by itself: a Paused the app
//! cannot end (the helper is missing, the app is not running) lasts until the app is next started,
//! which ends it at once and says so (ADR 0010).
//!
//! The same hold is the hook for #16: [`hold_for`] with `screen_lock` set, saved through
//! [`Keeper::keep`], goes when the state moves on.

#[cfg(test)]
mod tests;

use std::time::Duration;

use futures_channel::mpsc::UnboundedSender;

use crate::connection::{Command, State as Connection, Update};
use crate::daemon::{DeviceHandle, DeviceTarget, Error, Parameter};
use crate::protect::{HelperClient, Tightener};
use crate::protection::{
    self, Due, PAUSE_CHOICES, PAUSE_DEFAULT, Protection, Request, Values, Wanted, due, hold_for,
    values_of,
};
use crate::store::{File, Hold, State};

/// The ticket of every request the keeper makes on its own.
pub const TICKET: u64 = u64::MAX;

/// Seconds to wait before asking again after the daemon or the helper refused to end Paused.
pub const RETRY_SECONDS: u64 = 30;

/// How long the app waits for the helper when it quits with Paused still on.
pub const EXIT_WAIT: Duration = Duration::from_secs(3);

/// What the keeper wants shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notice {
    /// When Paused ends, in seconds since the epoch; `None` when no Paused is running.
    Deadline(Option<u64>),
    /// A device was let in while Paused (no rule matched it). The first thing to look at is whether
    /// it is an input device.
    LetIn(DeviceHandle),
    /// Paused is over. `late`: it was found at start, past its deadline or with none, so the user
    /// was not there when it should have ended. `let_in`: the devices let in meanwhile that this run
    /// saw, and so knows by handle.
    PausedEnded {
        late: bool,
        let_in: Vec<DeviceHandle>,
    },
    /// Ending Paused failed: the tray must show an error, never Protected. `outcome` is the
    /// request's own.
    EndFailed(protection::Outcome),
}

/// What the app keeps about the changes it made.
pub struct Keeper {
    file: File<State>,
    commands: UnboundedSender<Command>,
    protection: Option<Protection>,
    baseline: Option<Values>,
    /// Whether a state has been seen since the app started.
    seen: bool,
    /// A Paused the user asked for and the loop has not answered: its ticket and length.
    chosen: Option<(u64, u64)>,
    /// A request to end Paused is in flight.
    ending: bool,
    /// The `late` of the request that last started to end Paused, for the notice that follows.
    ended_late: bool,
    /// Not before this second.
    retry_after: u64,
    let_in: Vec<DeviceHandle>,
}

impl Keeper {
    #[must_use]
    pub const fn new(file: File<State>, commands: UnboundedSender<Command>) -> Self {
        Self {
            file,
            commands,
            protection: None,
            baseline: None,
            seen: false,
            chosen: None,
            ending: false,
            ended_late: false,
            retry_after: 0,
            let_in: Vec::new(),
        }
    }

    /// The values a stored hold goes back to: the baseline to judge the first state by, so a Paused
    /// the app left behind is seen as Paused and not as a baseline that lets unknown devices in.
    #[must_use]
    pub fn stored_baseline(&self) -> Option<Values> {
        self.file.value().hold.as_ref().and_then(values_of)
    }

    /// The hold now.
    #[must_use]
    pub const fn hold(&self) -> Option<&Hold> {
        self.file.value().hold.as_ref()
    }

    /// When Paused ends, in seconds since the epoch.
    #[must_use]
    pub fn deadline(&self) -> Option<u64> {
        self.hold().and_then(|hold| hold.paused_until)
    }

    /// Whether the daemon is Paused as far as the last state seen says.
    #[must_use]
    pub fn paused(&self) -> bool {
        self.protection == Some(Protection::Paused)
    }

    /// Why the state file is not used, if it is not.
    #[must_use]
    pub const fn problem(&self) -> Option<&crate::store::Problem> {
        self.file.problem()
    }

    /// The request for Paused for `minutes` (one of [`PAUSE_CHOICES`], else [`PAUSE_DEFAULT`]), to
    /// send to the loop. `ticket` is the caller's own number for it. The deadline is stored when
    /// the loop says it is done.
    pub fn pause(&mut self, ticket: u64, minutes: u64) -> Command {
        let minutes = if PAUSE_CHOICES.contains(&minutes) {
            minutes
        } else {
            PAUSE_DEFAULT
        };
        self.chosen = Some((ticket, minutes));
        Command::Protect(Request {
            ticket,
            wanted: Wanted::Paused,
            confirmed: false,
            unattended: false,
            check_only: false,
        })
    }

    /// Saves `hold` as the one to keep, or none.
    pub fn keep(&mut self, hold: Option<Hold>) -> Vec<Notice> {
        if self.file.value().hold == hold {
            return Vec::new();
        }
        let mut state = self.file.value().clone();
        state.hold = hold;
        if let Err(problem) = self.file.save(state) {
            log::warn!("hold not saved: {}: {}", problem.key(), problem.detail());
        }
        vec![Notice::Deadline(self.deadline())]
    }

    /// Takes in what the loop reported at `now`.
    pub fn hear(&mut self, update: &Update, now: u64) -> Vec<Notice> {
        match update {
            Update::State(Connection::Connected { .. }) => Vec::new(),
            Update::State(_) => {
                // handles and requests in flight are void once the daemon is out of reach
                self.protection = None;
                self.chosen = None;
                self.ending = false;
                self.let_in.clear();
                Vec::new()
            }
            Update::Protection {
                now: values,
                baseline,
                ..
            } => self.protection_changed(*values, *baseline, now),
            Update::Protected { request, outcome } => self.finished(request, outcome, now),
            Update::LetIn { device } if self.protection == Some(Protection::Paused) => {
                self.let_in.push(device.handle);
                vec![Notice::LetIn(device.handle)]
            }
            _ => Vec::new(),
        }
    }

    /// Looks at the clock: ends Paused when its deadline has come, and tries again when the last
    /// attempt failed.
    pub fn tick(&mut self, now: u64) -> Vec<Notice> {
        self.check(now, false)
    }

    /// Ends Paused now, without a prompt: the user chose to, or the app is quitting.
    pub fn end_now(&mut self, now: u64) {
        if self.protection == Some(Protection::Paused) {
            self.end(now, false);
        }
    }

    fn protection_changed(&mut self, values: Values, baseline: Values, now: u64) -> Vec<Notice> {
        let before = self.protection;
        let starting = !std::mem::replace(&mut self.seen, true);
        self.baseline = Some(baseline);
        let protection = Protection::of(values, baseline);
        self.protection = Some(protection);
        let mut notices = Vec::new();
        if before == Some(Protection::Paused) && protection != Protection::Paused {
            notices.push(Notice::PausedEnded {
                late: std::mem::take(&mut self.ended_late),
                let_in: std::mem::take(&mut self.let_in),
            });
        }
        notices.extend(self.check(now, starting));
        notices
    }

    fn finished(
        &mut self,
        request: &Request,
        outcome: &protection::Outcome,
        now: u64,
    ) -> Vec<Notice> {
        if request.ticket == TICKET {
            self.ending = false;
            return match outcome {
                protection::Outcome::Done => Vec::new(),
                protection::Outcome::Busy => {
                    // another change is running: try again soon, nobody needs to hear of it
                    self.retry_after = now + 2;
                    Vec::new()
                }
                other => {
                    self.retry_after = now + RETRY_SECONDS;
                    vec![Notice::EndFailed(other.clone())]
                }
            };
        }
        match self.chosen {
            Some((ticket, minutes)) if ticket == request.ticket => {
                self.chosen = None;
                if matches!(outcome, protection::Outcome::Done) {
                    let baseline = self.baseline.unwrap_or(Values::DEFAULT);
                    return self.keep(Some(hold_for(baseline, Some(now + minutes * 60), false)));
                }
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    /// Acts on what [`due`] says about the hold and the state.
    fn check(&mut self, now: u64, starting: bool) -> Vec<Notice> {
        let Some(protection) = self.protection else {
            return Vec::new();
        };
        match due(protection, self.hold(), now, starting) {
            Due::Wait => Vec::new(),
            Due::EndPaused { late } => {
                if !self.ending && now >= self.retry_after {
                    self.end(now, late);
                }
                Vec::new()
            }
            // the loop is still making the Paused the user chose, and its length is theirs
            Due::Adopt { .. } if self.chosen.is_some() => Vec::new(),
            Due::Adopt { paused_until } => {
                let baseline = self.baseline.unwrap_or(Values::DEFAULT);
                self.keep(Some(hold_for(baseline, Some(paused_until), false)))
            }
            Due::Forget => self.keep(None),
        }
    }

    fn end(&mut self, now: u64, late: bool) {
        if self.ending {
            return;
        }
        let request = Request {
            ticket: TICKET,
            wanted: Wanted::Protected,
            confirmed: false,
            unattended: true,
            check_only: false,
        };
        if self
            .commands
            .unbounded_send(Command::Protect(request))
            .is_ok()
        {
            self.ending = true;
            self.ended_late = late;
        } else {
            // the loop has ended; nothing is left to ask
            self.retry_after = now + RETRY_SECONDS;
        }
    }
}

/// Turns `hold`'s Paused off through `helper`, for the app that is quitting and cannot wait for
/// its loop: only what Paused changed goes back, and never to a value that loosens.
///
/// # Errors
/// The helper's own error; [`Error::Refused`] for a hold that names no values this client knows.
pub async fn end_with<T: Tightener>(helper: &T, hold: &Hold) -> Result<(), Error> {
    let values = values_of(hold)
        .ok_or_else(|| Error::Refused("the stored hold names no known values".to_owned()))?;
    debug_assert_ne!(values.implicit, DeviceTarget::Allow);
    helper
        .set(Parameter::ImplicitPolicyTarget(values.implicit))
        .await
        .map(|_| ())
}

/// [`end_with`] over the system bus, off the calling thread, for at most [`EXIT_WAIT`]: a quitting
/// app must not hang on a helper that does not answer.
///
/// # Errors
/// As [`end_with`]; [`Error::Other`] when the bus cannot be reached or the helper does not answer
/// in time.
pub fn end_on_exit(hold: &Hold) -> Result<(), Error> {
    let hold = hold.clone();
    let (done, answer) = std::sync::mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("usbguard-end-paused".to_owned())
        .spawn(move || {
            let result = futures_executor::block_on(async {
                let conn = zbus::Connection::system()
                    .await
                    .map_err(|e| Error::Other(e.to_string()))?;
                end_with(&HelperClient::new(conn), &hold).await
            });
            // why: a failed send means the app gave up waiting, and nobody is left to tell
            done.send(result).ok();
        });
    if let Err(error) = spawned {
        return Err(Error::Other(error.to_string()));
    }
    answer
        .recv_timeout(EXIT_WAIT)
        .unwrap_or_else(|_| Err(Error::Other("the helper did not answer".to_owned())))
}
