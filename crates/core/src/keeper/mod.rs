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
//! A device that Paused let in stays allowed when Paused ends: the daemon applies its policy only
//! to devices as they appear. So after [`GRACE_SECONDS`], in which the user can still Allow Always
//! from the notification, the keeper asks the loop to block the ones the policy would not let in
//! now ([`Command::BlockLetIn`]), through the helper ([`block_let_in`], ADR 0011). A device whose
//! block would leave no keyboard or mouse is kept and the user is told.
//!
//! Paused also ends when the screen locks, through the helper; without it nothing happens and the
//! window says so. Locked while the screen is locked (#16) uses the same hold, with `screen_lock`
//! set: when the window code says the screen locked ([`Keeper::screen`]) and the setting is on, the
//! keeper asks for Locked without a prompt, from Protected or from Paused (which it ends); when the
//! screen unlocks it goes back to the baseline and lists the devices blocked meanwhile. A Locked
//! the user chose by hand has no such hold and is left as it is.
//!
//! Every hold kept is also sent to the loop ([`Command::Hold`]), which needs it when
//! `org.usbguard1` gets a new owner. A hold that cannot be stored would not outlive a crash, so
//! Paused is refused before anything is asked of the daemon while the state file cannot be written
//! ([`Keeper::pause`]).

#[cfg(test)]
mod tests;

use std::time::Duration;

use futures_channel::mpsc::UnboundedSender;

use crate::connection::{Command, State as Connection, Update};
use crate::daemon::{Device, DeviceHandle, DeviceTarget, Error, Parameter};
use crate::guard::after_blocking;
use crate::protect::{HelperClient, Tightener};
use crate::protection::{
    self, Due, PAUSE_CHOICES, PAUSE_DEFAULT, Protection, Request, Values, Wanted, due, hold_for,
    values_of,
};
use crate::store::{File, Hold, Problem, State};

/// The ticket of the requests the keeper makes on its own to end Paused.
pub const TICKET: u64 = u64::MAX;
/// The ticket of the request for Locked as the screen locks.
pub const LOCK_TICKET: u64 = u64::MAX - 1;
/// The ticket of the request that leaves that Locked as the screen unlocks.
pub const UNLOCK_TICKET: u64 = u64::MAX - 2;

/// Seconds to wait before asking again after the daemon or the helper refused to end Paused.
pub const RETRY_SECONDS: u64 = 30;

/// Seconds between the end of Paused and the block of the devices it let in: time to Allow Always
/// from the notification.
pub const GRACE_SECONDS: u64 = 60;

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
    /// `block_at`: when the devices of `let_in` that the policy would not let in are blocked, in
    /// seconds since the epoch; `None` when they are not (no helper, or none to block).
    PausedEnded {
        late: bool,
        let_in: Vec<DeviceHandle>,
        block_at: Option<u64>,
    },
    /// The grace period is over and the devices Paused let in were dealt with, each as it says.
    LetInBlocked(Vec<(DeviceHandle, LetIn)>),
    /// The screen unlocked and Locked, switched on as it locked, is over. `blocked`: the devices
    /// plugged in and blocked meanwhile.
    Unlocked { blocked: Vec<DeviceHandle> },
    /// Switching to Locked as the screen locked (`locking`), or back as it unlocked, failed. It is
    /// tried again later; the request's own outcome reaches the tray as any other does.
    ScreenFailed {
        locking: bool,
        outcome: protection::Outcome,
    },
    /// Ending Paused failed: the tray must show an error, never Protected. `outcome` is the
    /// request's own.
    EndFailed(protection::Outcome),
}

/// What became of a device Paused let in, once the grace period is over.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LetIn {
    /// It is blocked until it is unplugged.
    Blocked,
    /// Nothing to do: it is gone, blocked already, or a rule lets it in now (the user chose Allow
    /// Always).
    Settled,
    /// Kept allowed: blocking it would leave no keyboard or mouse.
    LastInput,
    /// The helper could not block it: missing, refused by polkit, or the daemon failed.
    Failed(Error),
}

/// How a [`Command::BlockLetIn`] ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BlockOutcome {
    /// Another change was running; nothing was done.
    Busy,
    /// Each device, as it ended.
    Done(Vec<(DeviceHandle, LetIn)>),
}

/// What [`Update::Protection`] says beside the state.
#[derive(Clone, Copy)]
struct Reported {
    baseline: Values,
    helper: bool,
}

/// The screen lock as the window code last said, and what it brought about.
struct Screen {
    locked: bool,
    /// The setting "Locked while the screen is locked".
    enabled: bool,
    switch: Switch,
    /// Devices plugged in and blocked while Locked by the screen lock.
    blocked: Vec<DeviceHandle>,
}

/// Where the switch for the screen lock is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Switch {
    /// None is under way.
    Idle,
    /// A request for Locked (`true`) or back (`false`) is with the loop.
    Asking(bool),
    /// One failed or met another change, and is asked again once `retry_after` has passed.
    Retry,
    /// The request for Locked is done but the daemon's signal has not said Locked yet: the hold
    /// is not judged until it does.
    Confirming,
}

/// Where ending Paused is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum End {
    /// Nothing is asked.
    Idle,
    /// A request is with the loop. `wanted`: the user, or the app as it quits, asked for it.
    Asking { wanted: bool },
    /// The request the user asked for met another change: it is asked again.
    Again,
}

/// Devices to block when the grace period is over.
struct Pending {
    at: u64,
    devices: Vec<DeviceHandle>,
    /// The command is with the loop.
    sent: bool,
}

/// What the app keeps about the changes it made.
pub struct Keeper {
    file: File<State>,
    commands: UnboundedSender<Command>,
    protection: Option<Protection>,
    /// What the loop last said beside the state: the baseline and whether the helper is installed.
    reported: Option<Reported>,
    /// Whether a state has been seen since the app started.
    seen: bool,
    /// A Paused the user asked for and the loop has not answered: its ticket and length.
    chosen: Option<(u64, u64)>,
    ending: End,
    /// The `late` of the request that last started to end Paused, for the notice that follows.
    ended_late: bool,
    /// Not before this second.
    retry_after: u64,
    let_in: Vec<DeviceHandle>,
    pending: Option<Pending>,
    screen: Screen,
}

impl Keeper {
    #[must_use]
    pub const fn new(file: File<State>, commands: UnboundedSender<Command>) -> Self {
        Self {
            file,
            commands,
            protection: None,
            reported: None,
            seen: false,
            chosen: None,
            ending: End::Idle,
            ended_late: false,
            retry_after: 0,
            let_in: Vec::new(),
            pending: None,
            screen: Screen {
                locked: false,
                enabled: false,
                switch: Switch::Idle,
                blocked: Vec::new(),
            },
        }
    }

    /// Takes in whether the screen is locked now and whether the setting for Locked while it is
    /// locked is on, and acts on them.
    pub fn screen(&mut self, locked: bool, enabled: bool, now: u64) -> Vec<Notice> {
        self.screen.locked = locked;
        self.screen.enabled = enabled;
        self.check(now, false)
    }

    fn baseline(&self) -> Values {
        self.reported.map_or(Values::DEFAULT, |r| r.baseline)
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
    pub const fn problem(&self) -> Option<&Problem> {
        self.file.problem()
    }

    /// The path of the state file, if there is a home directory.
    #[must_use]
    pub fn path(&self) -> Option<&std::path::Path> {
        self.file.path()
    }

    /// The request for Paused for `minutes` (one of [`PAUSE_CHOICES`], else [`PAUSE_DEFAULT`]), to
    /// send to the loop. `ticket` is the caller's own number for it. The deadline is stored when
    /// the loop says it is done.
    ///
    /// # Errors
    /// The state file's problem when it cannot be written now (it is tried first): the hold would
    /// live only in memory, so nothing is asked of the daemon.
    pub fn pause(&mut self, ticket: u64, minutes: u64) -> Result<Command, Problem> {
        let state = self.file.value().clone();
        self.file.save(state)?;
        let minutes = if PAUSE_CHOICES.contains(&minutes) {
            minutes
        } else {
            PAUSE_DEFAULT
        };
        self.chosen = Some((ticket, minutes));
        Ok(Command::Protect(Request {
            ticket,
            wanted: Wanted::Paused,
            confirmed: false,
            unattended: false,
            check_only: false,
        }))
    }

    /// Saves `hold` as the one to keep, or none.
    pub fn keep(&mut self, hold: Option<Hold>) -> Vec<Notice> {
        if self.file.value().hold == hold {
            return Vec::new();
        }
        let mut state = self.file.value().clone();
        state.hold.clone_from(&hold);
        if let Err(problem) = self.file.save(state) {
            log::warn!("hold not saved: {}: {}", problem.key(), problem.detail());
        }
        // why: a failed send means the loop has ended, and has no more use for the hold
        self.commands.unbounded_send(Command::Hold(hold)).ok();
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
                self.ending = End::Idle;
                self.let_in.clear();
                self.pending = None;
                self.screen.switch = Switch::Idle;
                Vec::new()
            }
            Update::Blocked { device, .. } if self.held_by_screen() => {
                self.screen.blocked.push(device.handle);
                Vec::new()
            }
            Update::Protection {
                now: values,
                baseline,
                helper,
            } => self.protection_changed(
                *values,
                Reported {
                    baseline: *baseline,
                    helper: *helper,
                },
                now,
            ),
            Update::LetInBlocked(outcome) => self.blocked(outcome, now),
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
        self.block_due(now);
        self.check(now, false)
    }

    /// When a switch for the screen lock that failed or met another change is asked again, in
    /// seconds since the epoch: the app's timer has to run until then, as [`Keeper::tick`] asks it.
    #[must_use]
    pub fn retry_at(&self) -> Option<u64> {
        (self.screen.switch == Switch::Retry).then_some(self.retry_after)
    }

    /// When the devices Paused let in are blocked, if they are.
    #[must_use]
    pub fn block_at(&self) -> Option<u64> {
        self.pending.as_ref().map(|p| p.at)
    }

    /// Sends the block of the devices Paused let in once the grace period is over.
    fn block_due(&mut self, now: u64) {
        let Some(pending) = self.pending.as_mut() else {
            return;
        };
        if pending.sent || now < pending.at || self.protection == Some(Protection::Paused) {
            return;
        }
        if self
            .commands
            .unbounded_send(Command::BlockLetIn(pending.devices.clone()))
            .is_ok()
        {
            pending.sent = true;
        } else {
            // the loop has ended; nothing is left to ask
            self.pending = None;
        }
    }

    fn blocked(&mut self, outcome: &BlockOutcome, now: u64) -> Vec<Notice> {
        match outcome {
            BlockOutcome::Busy => {
                if let Some(pending) = self.pending.as_mut() {
                    pending.sent = false;
                    pending.at = now + 2;
                }
                Vec::new()
            }
            BlockOutcome::Done(results) => {
                self.pending = None;
                vec![Notice::LetInBlocked(results.clone())]
            }
        }
    }

    /// Ends Paused now, without a prompt: the user chose to, or the app is quitting.
    pub fn end_now(&mut self, now: u64) {
        if self.protection != Some(Protection::Paused) {
            return;
        }
        if let End::Asking { wanted } = &mut self.ending {
            *wanted = true;
        } else {
            self.ending = End::Again;
            self.end(now, false);
        }
    }

    fn protection_changed(&mut self, values: Values, reported: Reported, now: u64) -> Vec<Notice> {
        let before = self.protection;
        let starting = !std::mem::replace(&mut self.seen, true);
        self.reported = Some(reported);
        let protection = Protection::of(values, reported.baseline);
        self.protection = Some(protection);
        if protection != Protection::Paused && self.ending == End::Again {
            self.ending = End::Idle;
        }
        if protection == Protection::Locked && self.screen.switch == Switch::Confirming {
            self.screen.switch = Switch::Idle;
        }
        let mut notices = Vec::new();
        if protection == Protection::Paused {
            // a new Paused lets the devices in again; the user chose it
            self.pending = None;
        } else if before == Some(Protection::Paused) {
            let let_in = std::mem::take(&mut self.let_in);
            let block_at = (reported.helper && !let_in.is_empty()).then_some(now + GRACE_SECONDS);
            if let Some(at) = block_at {
                self.pending = Some(Pending {
                    at,
                    devices: let_in.clone(),
                    sent: false,
                });
            }
            notices.push(Notice::PausedEnded {
                late: std::mem::take(&mut self.ended_late),
                let_in,
                block_at,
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
        if request.ticket == LOCK_TICKET || request.ticket == UNLOCK_TICKET {
            return self.screen_finished(request.ticket == LOCK_TICKET, outcome, now);
        }
        if request.ticket == TICKET {
            let wanted = self.ending == End::Asking { wanted: true };
            self.ending = End::Idle;
            return match outcome {
                protection::Outcome::Done => Vec::new(),
                protection::Outcome::Busy => {
                    // another change is running: try again soon, nobody needs to hear of it
                    self.retry_after = now + 2;
                    if wanted {
                        self.ending = End::Again;
                    }
                    Vec::new()
                }
                other => {
                    // the user is told; the deadline, if it comes, tries again
                    self.retry_after = now + RETRY_SECONDS;
                    vec![Notice::EndFailed(other.clone())]
                }
            };
        }
        match self.chosen {
            Some((ticket, minutes)) if ticket == request.ticket => {
                self.chosen = None;
                if matches!(outcome, protection::Outcome::Done) {
                    let baseline = self.baseline();
                    return self.keep(Some(hold_for(baseline, Some(now + minutes * 60), false)));
                }
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    /// Whether the hold is the screen lock's, or one is being made.
    fn held_by_screen(&self) -> bool {
        self.screen.switch == Switch::Asking(true) || self.hold().is_some_and(|h| h.screen_lock)
    }

    fn screen_finished(
        &mut self,
        locking: bool,
        outcome: &protection::Outcome,
        now: u64,
    ) -> Vec<Notice> {
        self.screen.switch = Switch::Idle;
        let mut notices = match outcome {
            protection::Outcome::Done if locking => {
                // the daemon's signal may come after the reply: until it says Locked, the hold
                // would look like one the state has moved on from
                if self.protection != Some(Protection::Locked) {
                    self.screen.switch = Switch::Confirming;
                }
                let hold = hold_for(self.baseline(), None, true);
                self.keep(Some(hold))
            }
            protection::Outcome::Done => {
                let mut notices = self.keep(None);
                notices.push(Notice::Unlocked {
                    blocked: std::mem::take(&mut self.screen.blocked),
                });
                notices
            }
            protection::Outcome::Busy => {
                self.retry_after = now + 2;
                self.screen.switch = Switch::Retry;
                Vec::new()
            }
            other => {
                self.retry_after = now + RETRY_SECONDS;
                self.screen.switch = Switch::Retry;
                vec![Notice::ScreenFailed {
                    locking,
                    outcome: other.clone(),
                }]
            }
        };
        // the screen may have changed while the request was with the loop
        notices.extend(self.check(now, false));
        notices
    }

    /// Asks for Locked as the screen locks, or back as it unlocks, when that is due. `true` while
    /// such a request is with the loop, so the hold is not judged meanwhile.
    fn screen_due(&mut self, protection: Protection, now: u64) -> bool {
        if matches!(self.screen.switch, Switch::Asking(_)) {
            return true;
        }
        if now < self.retry_after {
            return false;
        }
        if self.screen.switch == Switch::Retry {
            // asked again below, or no longer wanted
            self.screen.switch = Switch::Idle;
        }
        let held = self.hold().is_some_and(|h| h.screen_lock);
        let helper = self.reported.is_some_and(|r| r.helper);
        let lock = self.screen.locked
            && self.screen.enabled
            && helper
            && !held
            && matches!(protection, Protection::Protected | Protection::Paused);
        let unlock = !self.screen.locked && held && protection == Protection::Locked;
        if !lock && !unlock {
            return false;
        }
        let request = Request {
            ticket: if lock { LOCK_TICKET } else { UNLOCK_TICKET },
            wanted: if lock {
                Wanted::Locked
            } else {
                Wanted::Protected
            },
            // the lock-out warning was given when the setting was turned on
            confirmed: true,
            unattended: true,
            check_only: false,
        };
        if self
            .commands
            .unbounded_send(Command::Protect(request))
            .is_err()
        {
            return false;
        }
        if lock {
            self.screen.blocked.clear();
        }
        self.screen.switch = Switch::Asking(lock);
        true
    }

    /// Acts on what [`due`] says about the hold and the state.
    fn check(&mut self, now: u64, starting: bool) -> Vec<Notice> {
        let Some(protection) = self.protection else {
            return Vec::new();
        };
        if self.screen_due(protection, now) || self.screen.switch == Switch::Confirming {
            return Vec::new();
        }
        if self.screen.locked && self.hold().is_some_and(|h| h.screen_lock) {
            // the daemon's signals may come after the request's end: the hold lasts until unlock
            return Vec::new();
        }
        if self.screen.locked
            && protection == Protection::Paused
            && self.reported.is_some_and(|r| r.helper)
        {
            // Paused ends as the screen locks, whether Locked follows or not
            if !self.asking_end() && now >= self.retry_after {
                self.end(now, false);
            }
            return Vec::new();
        }
        if self.ending == End::Again && protection == Protection::Paused {
            // ending it was asked for and met another change: ask again
            if !self.asking_end() && now >= self.retry_after {
                self.end(now, false);
            }
            return Vec::new();
        }
        match due(protection, self.hold(), now, starting) {
            Due::Wait => Vec::new(),
            Due::EndPaused { late } => {
                if !self.asking_end() && now >= self.retry_after {
                    self.end(now, late);
                }
                Vec::new()
            }
            // the loop is still making the Paused the user chose, and its length is theirs
            Due::Adopt { .. } if self.chosen.is_some() => Vec::new(),
            Due::Adopt { paused_until } => {
                let baseline = self.baseline();
                self.keep(Some(hold_for(baseline, Some(paused_until), false)))
            }
            Due::Shorten { paused_until } => {
                let hold = self.hold().cloned().map(|hold| Hold {
                    paused_until: Some(paused_until),
                    ..hold
                });
                self.keep(hold)
            }
            Due::Forget => self.keep(None),
        }
    }

    /// Whether a request to end Paused is with the loop.
    const fn asking_end(&self) -> bool {
        matches!(self.ending, End::Asking { .. })
    }

    fn end(&mut self, now: u64, late: bool) {
        if self.asking_end() {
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
            self.ending = End::Asking {
                wanted: self.ending == End::Again,
            };
            self.ended_late = late;
        } else {
            // the loop has ended; nothing is left to ask
            self.retry_after = now + RETRY_SECONDS;
        }
    }
}

/// Blocks, through `helper`, the devices of `handles` that Paused let in and that are still allowed,
/// skipping any whose block would leave no keyboard or mouse (`devices` and `other_inputs` as the
/// lock-out guard takes them). The helper itself refuses a device a rule lets in now: that one is
/// [`LetIn::Settled`].
pub async fn block_let_in<T: Tightener>(
    helper: Option<&T>,
    devices: &[Device],
    handles: &[DeviceHandle],
    other_inputs: usize,
) -> Vec<(DeviceHandle, LetIn)> {
    let mut chosen: Vec<DeviceHandle> = Vec::new();
    let mut results = Vec::new();
    for &handle in handles {
        let allowed = devices
            .iter()
            .any(|d| d.handle == handle && d.target == DeviceTarget::Allow);
        if !allowed {
            results.push((handle, LetIn::Settled));
            continue;
        }
        let mut with = chosen.clone();
        with.push(handle);
        if after_blocking(devices, &with, other_inputs).is_some() {
            results.push((handle, LetIn::LastInput));
            continue;
        }
        let result = match helper {
            None => LetIn::Failed(Error::NotRunning),
            Some(helper) => match helper.block(handle).await {
                Ok(()) => {
                    chosen.push(handle);
                    LetIn::Blocked
                }
                Err(Error::Refused(_)) => LetIn::Settled,
                Err(error) => LetIn::Failed(error),
            },
        };
        results.push((handle, result));
    }
    results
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
