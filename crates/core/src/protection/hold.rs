//! What the Helper changed in the daemon and has to undo (ADR 0025): Paused ends at its deadline,
//! Locked switched on by the screen lock goes when it unlocks. The [`Hold`] is the Helper's, in
//! `/run/usbguard-gui/hold.toml`; a frontend reads it with `ReadState` and judges the state by
//! its baseline ([`baseline_after_restart`]). The Helper ends Paused itself: nothing here has a
//! clock.

use serde::{Deserialize, Serialize};

use super::{Values, Wanted};
use crate::daemon::{DeviceTarget, InsertedDevicePolicy, Parameter, ParameterName};
use crate::text::Message;

/// What the Helper changed in the daemon and has to undo: the values to go back to, and when.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Hold {
    /// `InsertedDevicePolicy` and `ImplicitPolicyTarget` before the change, as the daemon names
    /// them: the baseline.
    #[serde(rename = "baseline-inserted")]
    pub inserted: String,
    #[serde(rename = "baseline-implicit")]
    pub implicit: String,
    /// When Paused ends, in seconds since the Unix epoch; `None` when not Paused.
    pub paused_until: Option<u64>,
    /// The logind session identity when Paused ends at logout.
    pub logout_session: Option<String>,
    /// Locked was switched on because the screen locked, and goes when it unlocks.
    pub screen_lock: bool,
    /// The daemon's ids of the devices connected when Paused began.
    pub present: Vec<u32>,
    /// When Paused ended, in seconds since the epoch, until a frontend settles it.
    pub ended: Option<u64>,
    /// The last attempt to end Paused failed: the frontends show the error state.
    pub end_failed: bool,
}

impl Hold {
    /// Whether this hold is a Paused that runs.
    #[must_use]
    pub const fn paused(&self) -> bool {
        self.paused_until.is_some() || self.logout_session.is_some()
    }
}

/// The lengths Paused offers, in minutes. There is no "until resumed".
pub const PAUSE_CHOICES: [u64; 3] = [5, 15, 60];
/// The Pause argument requesting restoration when the current desktop session ends.
pub const PAUSE_UNTIL_LOGOUT: u64 = 0;
/// The one chosen unless the user picks another.
pub const PAUSE_DEFAULT: u64 = 15;

/// A length Paused offers, as the question before it lists them ([`pause_choices`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PauseChoice {
    pub minutes: u64,
    /// It is the one chosen at first ([`PAUSE_DEFAULT`]).
    pub default: bool,
}

impl PauseChoice {
    /// Its words.
    #[must_use]
    pub const fn words(self) -> Message {
        Message::PauseLength {
            minutes: self.minutes,
        }
    }
}

/// The lengths Paused offers, in the order they are listed, with the one chosen at first.
pub fn pause_choices() -> impl Iterator<Item = PauseChoice> {
    PAUSE_CHOICES
        .into_iter()
        .chain([PAUSE_UNTIL_LOGOUT])
        .map(|minutes| PauseChoice {
            minutes,
            default: minutes == PAUSE_DEFAULT,
        })
}

/// The minutes of a pause as the user asked for them: a negative number (nothing readable) is
/// [`PAUSE_DEFAULT`]; the Keeper refuses a length that is not one of [`PAUSE_CHOICES`].
#[must_use]
pub fn pause_minutes(asked: i64) -> u64 {
    u64::try_from(asked).unwrap_or(PAUSE_DEFAULT)
}

/// The hold for going back to `baseline` later: until `paused_until` (seconds since the epoch)
/// for Paused, at unlock for the screen lock.
#[must_use]
pub fn hold_for(baseline: Values, paused_until: Option<u64>, screen_lock: bool) -> Hold {
    Hold {
        inserted: baseline.inserted.keyword().to_owned(),
        implicit: baseline.implicit.target().keyword().to_owned(),
        paused_until,
        screen_lock,
        ..Hold::default()
    }
}

/// The values a hold goes back to, when it names values this client knows.
#[must_use]
pub fn values_of(hold: &Hold) -> Option<Values> {
    let inserted = match Parameter::parse(ParameterName::InsertedDevicePolicy, &hold.inserted)? {
        Parameter::InsertedDevicePolicy(policy) => policy,
        Parameter::ImplicitPolicyTarget(_) => return None,
    };
    let implicit = match Parameter::parse(ParameterName::ImplicitPolicyTarget, &hold.implicit)? {
        Parameter::ImplicitPolicyTarget(target) => target,
        Parameter::InsertedDevicePolicy(_) => return None,
    };
    // a hold never goes back to letting unknown devices in, nor to keep
    (implicit != DeviceTarget::Allow && inserted != InsertedDevicePolicy::Keep)
        .then_some(Values { inserted, implicit })
}

/// The values the daemon has while `hold` is on: Locked over its baseline for the screen lock's,
/// Paused for the others.
#[must_use]
pub fn held_values(hold: &Hold) -> Option<Values> {
    let wanted = if hold.screen_lock {
        Wanted::Locked
    } else {
        Wanted::Paused
    };
    values_of(hold).map(|baseline| wanted.values(baseline))
}

/// The baseline once `org.usbguard1` has a new owner and the daemon's values are `found`. When
/// they are the ones `hold` made, only the bridge restarted and the daemon kept them: the hold's
/// baseline stays. Otherwise the daemon restarted with its configuration, which is the baseline
/// (and the hold no longer applies).
#[must_use]
pub fn baseline_after_restart(hold: Option<&Hold>, found: Values) -> Values {
    hold.filter(|hold| held_values(hold) == Some(found))
        .and_then(values_of)
        .unwrap_or(found)
}
