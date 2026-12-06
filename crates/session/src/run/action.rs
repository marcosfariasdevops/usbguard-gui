//! The actions of the desktop file (ADR 0033): Protect, Lock and Pause, asked for by a launch of
//! the app's program or on the bus, with the window open or closed. Each changes the state with
//! the call the status icon's menu and the window make. One asked for before the state is known
//! (the app was started for it) waits until it is; one that cannot be done says so in a
//! notification, since the window may be closed, and in the window when it is on screen.

use std::time::{Duration, Instant};

use usbguard_gui_core::connection::State;
use usbguard_gui_core::desktop::action::{Action, PAUSE_MINUTES};
use usbguard_gui_core::protection::Wanted;
use usbguard_gui_core::text::Message;

use super::Inner;
use super::notes::plain;
use crate::window::Order;

/// The key of the notification that says an action changed nothing.
const FAILED_KEY: &str = "action";

/// What the session keeps of the actions asked for.
pub struct Asked {
    /// How long an action waits for the protection state to be known ([`crate::ACTION_WAIT`]).
    wait: Duration,
    /// The action that waits for the state to be known, and until when it does. There is one
    /// place: an action asked for while another waits takes it, so the last one wins.
    waiting: Option<(Action, Instant)>,
    /// The connection said whether the daemon is reached, since it last started connecting.
    settled: bool,
    /// The Helper's state was read, or found to be none: whether Paused can be offered is known.
    helper_read: bool,
}

/// What becomes of the action that waited.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Turn {
    /// What it waited for is known: it is done now, or found to be impossible.
    Do(Action),
    /// It waited too long and is not done; the message says what was still missing.
    Late(Action, Message),
}

impl Asked {
    /// With the action the app was started for, if it was started for one, and how long an action
    /// waits for the state.
    pub fn new(started_for: Option<Action>, wait: Duration) -> Self {
        Self {
            wait,
            waiting: started_for.map(|action| (action, Instant::now() + wait)),
            settled: false,
            helper_read: false,
        }
    }

    /// `action` was asked for at `now`. It takes the place of one that still waits: the last one
    /// asked for wins, as the last click in a menu does.
    pub(super) fn ask(&mut self, action: Action, now: Instant) {
        self.waiting = Some((action, now + self.wait));
    }

    /// Takes in the state of the connection.
    pub const fn connection(&mut self, state: &State) {
        self.settled = !matches!(state, State::Connecting);
    }

    /// The Helper's `ReadState` was answered, or nothing answers it.
    pub const fn helper_read(&mut self) {
        self.helper_read = true;
    }

    /// When the action that waits is given up, while one waits.
    pub fn due(&self) -> Option<Instant> {
        self.waiting.map(|(_, until)| until)
    }

    /// What becomes of the action that waits, at `now`: nothing yet while what it needs is not
    /// known and its wait is not over. `connected` is whether the daemon is reached, `state_known`
    /// whether the protection state is.
    pub(super) fn turn(
        &mut self,
        now: Instant,
        connected: bool,
        state_known: bool,
    ) -> Option<Turn> {
        let (action, until) = self.waiting?;
        // without the daemon there is nothing to wait for: the action fails now, and says so
        let ready = self.settled
            && (!connected || (state_known && (action != Action::Pause || self.helper_read)));
        if !ready && now < until {
            return None;
        }
        self.waiting = None;
        Some(if ready {
            Turn::Do(action)
        } else if self.settled && connected {
            // the daemon is reached: its state, or the Helper's for Pause, did not come
            Turn::Late(action, Message::ActionStateUnknown)
        } else {
            Turn::Late(action, Message::ProtectionNotConnectedHint)
        })
    }
}

impl Inner {
    /// An action of the desktop file was asked for: done once the state is known, which it
    /// usually is already. One that still waits is dropped for it ([`Asked::ask`]).
    pub(super) fn desktop_action(&mut self, action: Action) {
        log::info!("the desktop file's action {} was asked for", action.name());
        self.outside.asked.ask(action, Instant::now());
    }

    /// Does the action that waits, when the state is known by `now` or it has waited too long.
    pub(super) fn act_asked(&mut self, now: Instant) {
        let state_known = self.shown.as_ref().is_some_and(|view| view.shown.is_some());
        let action = match self.outside.asked.turn(now, self.connected, state_known) {
            None => return,
            Some(Turn::Late(action, why)) => {
                log::warn!(
                    "the action {} waited too long for the protection state: not done",
                    action.name()
                );
                self.action_not_tried(&why);
                return;
            }
            Some(Turn::Do(action)) => action,
        };
        if !self.connected {
            self.action_not_tried(&Message::ProtectionNotConnectedHint);
            return;
        }
        if action == Action::Pause && !self.keeper.can_pause() {
            // a desktop file cannot leave an action out where Paused is not offered; the window
            // gets the outcome of the call below, as it does from its own menu
            self.note_action_failed(&Message::PauseUnavailable);
        }
        // the calls the status icon's menu makes
        match action {
            Action::Protect => self.protect(Wanted::Protected, false, false),
            Action::Lock => self.protect(Wanted::Locked, false, false),
            Action::Pause => self.pause(PAUSE_MINUTES),
        }
    }

    /// An action was given up before any call was made, so no outcome reaches the window: the
    /// notification says `why`, and a window that is on screen says it too.
    fn action_not_tried(&mut self, why: &Message) {
        self.note_action_failed(why);
        if self.outside.window.on_screen() {
            self.order(Order::Say(why.clone()));
        }
    }

    /// Says that an action of the desktop file changed nothing, and `why`.
    fn note_action_failed(&mut self, why: &Message) {
        let note = plain(
            self.say(&Message::NoteActionFailedTitle),
            self.say(why),
            "dialog-warning",
        );
        self.notify(FAILED_KEY, note);
    }
}

#[cfg(test)]
mod tests;
