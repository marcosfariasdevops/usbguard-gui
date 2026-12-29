//! What the session does about Paused and the screen lock (ADR 0025), with no Qt and no clock of
//! its own.
//!
//! The Helper keeps the hold and ends Paused at its deadline; the session never does. The
//! [`Keeper`] is told what the connection loop reports ([`Keeper::hear`]) and what the Helper's
//! `ReadState` answers ([`Keeper::helper_state`]), and asks the loop for what is left to the
//! session:
//!
//! - Paused, through the Helper's own password prompt ([`Keeper::pause`]), offered only when the
//!   Helper says it can keep a deadline. An allowing state with no Paused hold of the Helper's is
//!   Custom ([`Keeper::shown`]) and is left alone.
//! - Paused ends as the screen locks (`EndPaused`), whether or not Locked follows; without the
//!   Helper nothing happens and the window says so. Locked while the screen is locked (#16): when
//!   the window code says the screen locked ([`Keeper::screen`]) and the setting is on, the keeper
//!   asks for `LockForScreen`, from Protected or from Paused (which it ends); when the screen
//!   unlocks, `UnlockForScreen`, and it lists the devices blocked meanwhile. A Locked the user
//!   chose has no such hold and is left as it is.
//! - A device that Paused let in stays allowed when Paused ends: the daemon applies its policy only
//!   to devices as they appear. When the hold says Paused `ended`, the keeper asks the loop which
//!   connected, allowed devices were not there when it began (the hold's `present`,
//!   [`Command::FindLetIn`]) and says so. After [`GRACE_SECONDS`], in which the user can still
//!   Allow Always from the notification, it asks the loop to block them ([`Command::BlockLetIn`])
//!   through the Helper ([`block_let_in`], ADR 0011), then has the ended hold settled
//!   ([`Notice::Settle`]). The same happens once for a Paused that ended while no frontend ran. A
//!   device whose block would leave no keyboard or mouse is kept and the user is told. A new Paused
//!   in the grace period cancels the block. Only the app that runs the background part
//!   ([`Keeper::background`]) does this; another one only shows the state.
//!
//! Every hold the Helper reports is also sent to the loop ([`Command::Hold`]), which judges the
//! state by its baseline. Whoever drives the keeper hands it every update and every `ReadState`
//! answer, calls [`Keeper::tick`] now and then, all with the time in seconds since the epoch,
//! and acts on the [`Notice`]s that come back.

#[cfg(test)]
mod tests;

use futures_channel::mpsc::UnboundedSender;

use crate::connection::{Command, State as Connection, Update};
use crate::daemon::{Device, DeviceHandle, DeviceTarget, Error};
use crate::devices;
use crate::guard::after_blocking;
use crate::protect::{HelperState, Tightener};
use crate::protection::{
    self, HelperCall, Hold, PAUSE_CHOICES, PAUSE_DEFAULT, PAUSE_UNTIL_LOGOUT, Protection, Request,
    Values, Wanted,
};
use crate::rules_view::RemoveOutcome;

/// The ticket of the requests the keeper makes on its own to end Paused.
pub const TICKET: u64 = u64::MAX;
/// The ticket of the request for Locked as the screen locks.
pub const LOCK_TICKET: u64 = u64::MAX - 1;
/// The ticket of the request that leaves that Locked as the screen unlocks.
pub const UNLOCK_TICKET: u64 = u64::MAX - 2;

/// Seconds to wait before asking again after the Helper refused or failed a change.
pub const RETRY_SECONDS: u64 = 30;

/// Seconds between telling the user what Paused let in and blocking it: time to Allow Always from
/// the notification.
pub const GRACE_SECONDS: u64 = 60;

/// What the keeper wants shown or done.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notice {
    /// When Paused ends, in seconds since the epoch; `None` when no Paused is running.
    Deadline(Option<u64>),
    /// A device was let in while Paused (no rule matched it). The first thing to look at is whether
    /// it is an input device.
    LetIn(DeviceHandle),
    /// Paused is over. `late`: it ended while this run did not see it running (no frontend ran).
    /// `let_in`: the devices connected and allowed now that were not there when it began.
    /// `block_at`: when those the policy would not let in are blocked, in seconds since the epoch;
    /// `None` when they are not (no helper, or none to block).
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
    /// Ending Paused as the screen locked failed: the tray must show an error, never Protected.
    /// `outcome` is the request's own.
    EndFailed(protection::Outcome),
    /// Ask the Helper for its state again (`ReadState`) and hand it to [`Keeper::helper_state`]: a
    /// change the keeper asked for is done.
    ReadState,
    /// Ask the Helper to forget the ended hold (`Settle`): what Paused let in was dealt with.
    Settle,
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
    /// One failed or met another change, and is asked again once `retry_after` has passed; one
    /// that met another change also as soon as that change ends.
    Retry,
    /// One for Locked (`true`) or back is done, and the Helper's state that shows it has not been
    /// read yet: the hold is not judged until it is. `read`: a state that did not show it came,
    /// which may have been read before the change; the next one is taken as it is.
    Confirming { lock: bool, read: bool },
}

/// What a request of the keeper's own that is asked again waits for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Wait {
    /// The clock alone: `retry_after`.
    Clock,
    /// It met another change (`Busy`): the loop saying that a change ended, or `retry_after`,
    /// whichever comes first.
    Change,
}

/// Devices to block when the grace period is over.
struct Pending {
    at: u64,
    devices: Vec<DeviceHandle>,
    /// The command is with the loop.
    sent: bool,
    /// The command met another change (`Busy`): it is sent again as soon as the loop says a change
    /// ended, or at `at`, whichever comes first.
    met_busy: bool,
}

/// What the session keeps about Paused and the screen lock while it runs.
pub struct Keeper {
    commands: UnboundedSender<Command>,
    protection: Option<Protection>,
    /// What the loop last said beside the state: the baseline and whether the helper is installed.
    reported: Option<Reported>,
    /// What the Helper's `ReadState` last answered; `None` without a Helper that answers it.
    helper: Option<HelperState>,
    /// The ticket of a Paused the user asked for and the loop has not answered.
    chosen: Option<u64>,
    /// A request to end Paused is with the loop.
    ending: bool,
    /// Not before this second.
    retry_after: u64,
    /// What ends the wait for `retry_after`.
    wait: Wait,
    /// The `ended` of the hold whose let-in devices this run has dealt with, or is dealing with.
    handled: Option<u64>,
    /// The `ended` of the hold a [`Command::FindLetIn`] with the loop is for.
    finding: Option<u64>,
    /// This run saw the Helper's Paused running, so its end is not news from before.
    saw_paused: bool,
    pending: Option<Pending>,
    screen: Screen,
    /// This app runs the background part (ADR 0024): it deals with what Paused let in.
    background: bool,
}

impl Keeper {
    #[must_use]
    pub const fn new(commands: UnboundedSender<Command>) -> Self {
        Self {
            commands,
            protection: None,
            reported: None,
            helper: None,
            chosen: None,
            ending: false,
            retry_after: 0,
            wait: Wait::Clock,
            handled: None,
            finding: None,
            saw_paused: false,
            pending: None,
            screen: Screen {
                locked: false,
                enabled: false,
                switch: Switch::Idle,
                blocked: Vec::new(),
            },
            background: true,
        }
    }

    /// Whether this app runs the background part (ADR 0024); on until told otherwise. Only that app
    /// blocks what Paused let in and settles the ended hold (ADR 0025): another one only shows the
    /// state. An app that takes the background part over deals with an ended hold it finds then, as
    /// one that starts does.
    pub fn background(&mut self, on: bool, now: u64) -> Vec<Notice> {
        self.background = on;
        self.check(now)
    }

    /// Takes in whether the screen is locked now and whether the setting for Locked while it is
    /// locked is on, and acts on them.
    pub fn screen(&mut self, locked: bool, enabled: bool, now: u64) -> Vec<Notice> {
        let changed = self.screen.locked != locked || self.screen.enabled != enabled;
        self.screen.locked = locked;
        self.screen.enabled = enabled;
        if changed && locked && enabled && (self.helper.is_none() || !self.helper_installed()) {
            log::info!(
                "the screen is locked and Locked follows it, but no Helper answers ReadState: Locked is not asked for"
            );
        }
        self.check(now)
    }

    /// The Helper's hold now.
    #[must_use]
    pub fn hold(&self) -> Option<&Hold> {
        self.helper.as_ref().and_then(|state| state.hold.as_ref())
    }

    /// When Paused ends, in seconds since the epoch, as the Helper says.
    #[must_use]
    pub fn deadline(&self) -> Option<u64> {
        self.hold().and_then(|hold| hold.paused_until)
    }

    /// Whether the Helper's Paused runs.
    fn helper_paused(&self) -> bool {
        self.hold().is_some_and(Hold::paused)
    }

    /// Whether the helper is installed, as the loop last said.
    fn helper_installed(&self) -> bool {
        self.reported.is_some_and(|r| r.helper)
    }

    /// The state to show, as far as the last state seen says: a daemon that lets unknown devices in
    /// with no Paused hold of the Helper's (and none being made) is Custom.
    #[must_use]
    pub fn shown(&self) -> Option<Protection> {
        match self.protection {
            Some(Protection::Paused) if !self.helper_paused() && self.chosen.is_none() => {
                Some(Protection::Custom)
            }
            other => other,
        }
    }

    /// Whether Paused can be offered: the Helper is installed and says it can keep a deadline.
    #[must_use]
    pub fn can_pause(&self) -> bool {
        self.helper_installed() && self.helper.as_ref().is_some_and(|state| state.can_pause)
    }

    /// Whether the Helper's last attempt to end Paused failed: the tray shows an error, never
    /// Protected, until an end succeeds.
    #[must_use]
    pub fn end_failed(&self) -> bool {
        self.hold().is_some_and(|hold| hold.end_failed)
    }

    /// The request for Paused for `minutes` (one of [`PAUSE_CHOICES`], else [`PAUSE_DEFAULT`]), to
    /// send to the loop; `None` when Paused cannot be offered ([`Keeper::can_pause`]). `ticket` is
    /// the caller's own number for it. The Helper asks for the password and keeps the deadline.
    pub fn pause(&mut self, ticket: u64, minutes: u64) -> Option<Command> {
        if !self.can_pause() {
            return None;
        }
        let minutes = if minutes == PAUSE_UNTIL_LOGOUT || PAUSE_CHOICES.contains(&minutes) {
            minutes
        } else {
            PAUSE_DEFAULT
        };
        self.chosen = Some(ticket);
        Some(Command::Helper {
            request: Request {
                ticket,
                wanted: Wanted::Paused,
                confirmed: false,
                unattended: false,
                check_only: false,
            },
            call: HelperCall::Pause(minutes),
        })
    }

    /// Takes in what the Helper's `ReadState` answered at `now`, or `None` when there is no
    /// Helper that answers it.
    pub fn helper_state(&mut self, state: Option<HelperState>, now: u64) -> Vec<Notice> {
        let before = self.hold().cloned();
        self.helper = state;
        let hold = self.hold().cloned();
        if let Switch::Confirming { lock, read } = self.screen.switch {
            let shown = self.hold().is_some_and(|h| h.screen_lock) == lock;
            self.screen.switch = if shown || read {
                Switch::Idle
            } else {
                Switch::Confirming { lock, read: true }
            };
        }
        if self.helper_paused() {
            self.saw_paused = true;
        }
        let mut notices = Vec::new();
        if before != hold {
            // why: a failed send means the loop has ended, and has no more use for the hold
            self.commands
                .unbounded_send(Command::Hold(hold.clone()))
                .ok();
        }
        let until = hold.as_ref().and_then(|hold| hold.paused_until);
        if before.and_then(|hold| hold.paused_until) != until {
            notices.push(Notice::Deadline(until));
        }
        notices.extend(self.check(now));
        notices
    }

    /// Takes in what the loop reported at `now`. The loop does one change at a time, so the end of
    /// any change is when a request of the keeper's that met it is asked again.
    pub fn hear(&mut self, update: &Update, now: u64) -> Vec<Notice> {
        let ended = ended_a_change(update);
        let free = ended && self.wait == Wait::Change;
        if free {
            self.wait = Wait::Clock;
            self.retry_after = now;
        }
        // a Paused that began lets the devices in again: its state, which follows, drops the block
        let paused = matches!(
            update,
            Update::Protected {
                request: Request {
                    wanted: Wanted::Paused,
                    ..
                },
                outcome: protection::Outcome::Done,
            }
        );
        let block = ended
            && !paused
            && self
                .pending
                .as_mut()
                .is_some_and(|pending| std::mem::take(&mut pending.met_busy));
        let mut notices = self.heard(update, now);
        if block {
            if let Some(pending) = self.pending.as_mut() {
                pending.at = now;
            }
            self.block_due(now);
        }
        if free {
            notices.extend(self.check(now));
        }
        notices
    }

    fn heard(&mut self, update: &Update, now: u64) -> Vec<Notice> {
        match update {
            Update::State(Connection::Connected { .. }) => Vec::new(),
            Update::State(_) => {
                // handles and requests in flight are void once the daemon is out of reach
                self.protection = None;
                self.chosen = None;
                self.ending = false;
                self.wait = Wait::Clock;
                self.finding = None;
                if self.pending.take().is_some() {
                    // the devices are found again from the hold once the daemon is back
                    self.handled = None;
                }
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
            Update::FoundLetIn(handles) => self.found(handles, now),
            Update::Protected { request, outcome } => self.finished(request, outcome, now),
            Update::LetIn { device } if self.protection == Some(Protection::Paused) => {
                vec![Notice::LetIn(device.handle)]
            }
            _ => Vec::new(),
        }
    }

    /// Looks at the clock: blocks what Paused let in once the grace period is over, and asks again
    /// for a change that failed or met another one.
    pub fn tick(&mut self, now: u64) -> Vec<Notice> {
        self.block_due(now);
        self.check(now)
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
            pending.met_busy = false;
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
                    pending.met_busy = true;
                }
                Vec::new()
            }
            BlockOutcome::Done(results) => {
                if self.pending.take().is_none() {
                    // a new Paused or a daemon out of reach dropped the block meanwhile
                    return Vec::new();
                }
                vec![Notice::LetInBlocked(results.clone()), Notice::Settle]
            }
        }
    }

    /// The loop's answer to [`Command::FindLetIn`]: tells the user and starts the grace period.
    fn found(&mut self, handles: &[DeviceHandle], now: u64) -> Vec<Notice> {
        let Some(ended) = self.finding.take() else {
            return Vec::new();
        };
        self.handled = Some(ended);
        if self.protection == Some(Protection::Paused) {
            // a new Paused lets them in again; the user chose it
            return Vec::new();
        }
        let late = !std::mem::take(&mut self.saw_paused);
        let block_at =
            (self.helper_installed() && !handles.is_empty()).then_some(now + GRACE_SECONDS);
        if let Some(at) = block_at {
            self.pending = Some(Pending {
                at,
                devices: handles.to_vec(),
                sent: false,
                met_busy: false,
            });
        }
        let mut notices = Vec::new();
        // a Paused that ended unseen and let nothing in is no news
        if !late || !handles.is_empty() {
            notices.push(Notice::PausedEnded {
                late,
                let_in: handles.to_vec(),
                block_at,
            });
        }
        if block_at.is_none() {
            notices.push(Notice::Settle);
        }
        notices
    }

    fn protection_changed(&mut self, values: Values, reported: Reported, now: u64) -> Vec<Notice> {
        self.reported = Some(reported);
        let protection = Protection::of(values, reported.baseline);
        self.protection = Some(protection);
        if protection == Protection::Paused {
            // a new Paused lets the devices in again; the user chose it
            self.pending = None;
        }
        self.check(now)
    }

    fn finished(
        &mut self,
        request: &Request,
        outcome: &protection::Outcome,
        now: u64,
    ) -> Vec<Notice> {
        if matches!(request.ticket, TICKET | LOCK_TICKET | UNLOCK_TICKET) {
            // only a request that met another change waits for that one's end
            self.wait = if matches!(outcome, protection::Outcome::Busy) {
                Wait::Change
            } else {
                Wait::Clock
            };
        }
        if request.ticket == LOCK_TICKET || request.ticket == UNLOCK_TICKET {
            return self.screen_finished(request.ticket == LOCK_TICKET, outcome, now);
        }
        if request.ticket == TICKET {
            self.ending = false;
            return match outcome {
                protection::Outcome::Done => vec![Notice::ReadState],
                protection::Outcome::Busy => {
                    // another change is running: try again when it ends, or soon; nobody needs to
                    // hear of it
                    self.retry_after = now + 2;
                    Vec::new()
                }
                other => {
                    // the user is told; the next check tries again
                    self.retry_after = now + RETRY_SECONDS;
                    vec![Notice::EndFailed(other.clone())]
                }
            };
        }
        if self.chosen == Some(request.ticket) {
            self.chosen = None;
            if matches!(outcome, protection::Outcome::Done) {
                return vec![Notice::ReadState];
            }
        }
        Vec::new()
    }

    /// Whether the hold is the screen lock's, or one is being made.
    fn held_by_screen(&self) -> bool {
        matches!(
            self.screen.switch,
            Switch::Asking(true) | Switch::Confirming { lock: true, .. }
        ) || self.hold().is_some_and(|h| h.screen_lock)
    }

    fn screen_finished(
        &mut self,
        locking: bool,
        outcome: &protection::Outcome,
        now: u64,
    ) -> Vec<Notice> {
        self.screen.switch = Switch::Idle;
        let mut notices = match outcome {
            protection::Outcome::Done => {
                // until the Helper's state shows it, the hold would look as before
                self.screen.switch = Switch::Confirming {
                    lock: locking,
                    read: false,
                };
                let mut notices = vec![Notice::ReadState];
                if !locking {
                    notices.push(Notice::Unlocked {
                        blocked: std::mem::take(&mut self.screen.blocked),
                    });
                }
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
        notices.extend(self.check(now));
        notices
    }

    /// Asks for Locked as the screen locks, or back as it unlocks, when that is due. `true` while
    /// such a request is with the loop or waits for the Helper's state, so the hold is not judged
    /// meanwhile.
    fn screen_due(&mut self, protection: Protection, now: u64) -> bool {
        if matches!(
            self.screen.switch,
            Switch::Asking(_) | Switch::Confirming { .. }
        ) {
            return true;
        }
        if now < self.retry_after {
            return false;
        }
        if self.screen.switch == Switch::Retry {
            // asked again below, or no longer wanted
            self.screen.switch = Switch::Idle;
        }
        // the screen lock's hold is the Helper's: without one that answers ReadState, nothing
        if self.helper.is_none() || !self.helper_installed() {
            return false;
        }
        let held = self.hold().is_some_and(|h| h.screen_lock);
        let lock = self.screen.locked
            && self.screen.enabled
            && !held
            && matches!(protection, Protection::Protected | Protection::Paused);
        // the hold also ends when the setting is turned off: the way out of a lock kept after its
        // source went (ADR 0029)
        let unlock = (!self.screen.locked || !self.screen.enabled) && held;
        if !lock && !unlock {
            return false;
        }
        let command = Command::Helper {
            request: Request {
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
            },
            call: if lock {
                HelperCall::LockForScreen
            } else {
                HelperCall::UnlockForScreen
            },
        };
        if self.commands.unbounded_send(command).is_err() {
            return false;
        }
        log::info!(
            "screen lock: asking the Helper for {}",
            if lock { "Locked" } else { "Protected" }
        );
        if lock {
            self.screen.blocked.clear();
        }
        self.screen.switch = Switch::Asking(lock);
        true
    }

    /// Acts on the screen lock and the Helper's hold as they are now.
    fn check(&mut self, now: u64) -> Vec<Notice> {
        let Some(protection) = self.shown() else {
            return Vec::new();
        };
        if self.screen_due(protection, now) {
            return Vec::new();
        }
        if self.screen.locked && self.helper_paused() && self.helper_installed() {
            // Paused ends as the screen locks, whether Locked follows or not
            if !self.ending && now >= self.retry_after {
                self.end(now);
            }
            return Vec::new();
        }
        self.reconcile();
        Vec::new()
    }

    /// Asks the loop which devices a Paused that ended let in, once per end.
    fn reconcile(&mut self) {
        if !self.background {
            return;
        }
        let Some(hold) = self.hold() else {
            return;
        };
        let Some(ended) = hold.ended else {
            return;
        };
        // the daemon still lets them in: there is nothing to block yet
        if hold.end_failed
            || self.protection == Some(Protection::Paused)
            || self.handled == Some(ended)
            || self.finding.is_some()
        {
            return;
        }
        let present = hold.present.clone();
        if self
            .commands
            .unbounded_send(Command::FindLetIn(present))
            .is_ok()
        {
            self.finding = Some(ended);
        }
    }

    fn end(&mut self, now: u64) {
        let command = Command::Helper {
            request: Request {
                ticket: TICKET,
                wanted: Wanted::Protected,
                confirmed: false,
                unattended: true,
                check_only: false,
            },
            call: HelperCall::EndPaused,
        };
        if self.commands.unbounded_send(command).is_ok() {
            self.ending = true;
        } else {
            // the loop has ended; nothing is left to ask
            self.retry_after = now + RETRY_SECONDS;
        }
    }
}

/// Whether `update` says a change the loop was doing is over and the loop can take the next: its
/// answer, unless that is `Busy`, which is the answer to a change that never began, or says the
/// daemon is out of reach, when a request asked again would only fail and the clock decides as
/// before.
fn ended_a_change(update: &Update) -> bool {
    const fn away(error: &Error) -> bool {
        matches!(error, Error::NotRunning | Error::NotReady)
    }
    match update {
        Update::Finished { outcome, .. } => match outcome {
            devices::Outcome::Busy => false,
            devices::Outcome::Failed { error, .. } => !away(error),
            _ => true,
        },
        Update::Removed { outcome, .. } => match outcome {
            RemoveOutcome::Busy => false,
            RemoveOutcome::Failed(error) => !away(error),
            _ => true,
        },
        Update::Protected { outcome, .. } => match outcome {
            protection::Outcome::Busy => false,
            protection::Outcome::Failed(error) => !away(error),
            _ => true,
        },
        Update::LetInBlocked(outcome) => match outcome {
            BlockOutcome::Busy => false,
            BlockOutcome::Done(results) => !results
                .iter()
                .any(|(_, let_in)| matches!(let_in, LetIn::Failed(error) if away(error))),
        },
        _ => false,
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
