//! The actions of the desktop file (ADR 0033): Protect, Lock and Pause, asked for by a launch of
//! the app's program or on the bus, with the window open or closed. Each changes the state with
//! the call the status icon's menu and the window make. One asked for before the state is known
//! (the app was started for it) waits until it is; one that cannot be done says so in a
//! notification, since the window may be closed.

use std::time::{Duration, Instant};

use usbguard_gui_core::connection::State;
use usbguard_gui_core::desktop::action::{Action, PAUSE_MINUTES};
use usbguard_gui_core::protection::Wanted;
use usbguard_gui_core::text::Message;

use super::Inner;
use super::notes::plain;

/// How long an action waits for the protection state to be known. One that waited longer is not
/// done: the user asked for it now, not for whenever the daemon answers.
const WAIT: Duration = Duration::from_secs(30);

/// The key of the notification that says an action changed nothing.
const FAILED_KEY: &str = "action";

/// What the session keeps of the actions asked for.
#[derive(Default)]
pub struct Asked {
    /// The action that waits for the state to be known, and until when it does.
    waiting: Option<(Action, Instant)>,
    /// The connection said whether the daemon is reached, since it last started connecting.
    settled: bool,
    /// The Helper's state was read, or found to be none: whether Paused can be offered is known.
    helper_read: bool,
}

impl Asked {
    /// With the action the app was started for, if it was started for one.
    pub fn started_for(action: Option<Action>) -> Self {
        Self {
            waiting: action.map(|action| (action, Instant::now() + WAIT)),
            ..Self::default()
        }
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
}

impl Inner {
    /// An action of the desktop file was asked for: done once the state is known, which it
    /// usually is already.
    pub(super) fn desktop_action(&mut self, action: Action) {
        log::info!("the desktop file's action {} was asked for", action.name());
        self.outside.asked.waiting = Some((action, Instant::now() + WAIT));
    }

    /// Does the action that waits, when the state is known by `now` or it has waited too long.
    pub(super) fn act_asked(&mut self, now: Instant) {
        let Some((action, until)) = self.outside.asked.waiting else {
            return;
        };
        let asked = &self.outside.asked;
        let state_known = self.shown.as_ref().is_some_and(|view| view.shown.is_some());
        // without the daemon there is nothing to wait for: the action fails now, and says so
        let ready = asked.settled
            && (!self.connected || (state_known && (action != Action::Pause || asked.helper_read)));
        if !ready && now < until {
            return;
        }
        self.outside.asked.waiting = None;
        if !ready {
            log::warn!(
                "the action {} waited too long for the protection state: not done",
                action.name()
            );
            self.note_action_failed(&Message::ProtectionNotConnectedHint);
            return;
        }
        if !self.connected {
            self.note_action_failed(&Message::ProtectionNotConnectedHint);
        } else if action == Action::Pause && !self.keeper.can_pause() {
            // a desktop file cannot leave an action out where Paused is not offered
            self.note_action_failed(&Message::PauseUnavailable);
        }
        // the calls the status icon's menu makes
        match action {
            Action::Protect => self.protect(Wanted::Protected, false, false),
            Action::Lock => self.protect(Wanted::Locked, false, false),
            Action::Pause => self.pause(PAUSE_MINUTES),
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
