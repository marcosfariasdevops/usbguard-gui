//! What the Helper changed in the daemon and has to undo (ADR 0025): Paused ends at its deadline,
//! Locked switched on by the screen lock goes when it unlocks. The [`Hold`] is the Helper's, in
//! `/run/usbguard-gui/hold.toml`; a frontend reads it with `ReadState`.

use serde::{Deserialize, Serialize};

use super::{Protection, Values, Wanted};
use crate::daemon::{DeviceTarget, InsertedDevicePolicy, Parameter, ParameterName};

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
        self.paused_until.is_some()
    }
}

/// The lengths Paused offers, in minutes. There is no "until resumed".
pub const PAUSE_CHOICES: [u64; 3] = [5, 15, 60];
/// The one chosen unless the user picks another, and the one a Paused made elsewhere gets.
pub const PAUSE_DEFAULT: u64 = 15;
/// The longest of [`PAUSE_CHOICES`] (they are in order): no Paused has more time left than this,
/// even when the clock is set back.
pub const PAUSE_LONGEST: u64 = PAUSE_CHOICES[PAUSE_CHOICES.len() - 1];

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

/// What to do about the hold, given the state now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Due {
    /// Nothing yet.
    Wait,
    /// Paused has to end now, without a prompt. `late`: it was found when the app started, past
    /// its deadline or with none, so the user is told.
    EndPaused { late: bool },
    /// Paused was made elsewhere while the app runs: give it the default length from now.
    Adopt { paused_until: u64 },
    /// More time is left than [`PAUSE_LONGEST`] (the clock was set back): end at `paused_until`.
    Shorten { paused_until: u64 },
    /// The hold no longer applies (the state moved on, or the daemon restarted): forget it.
    Forget,
}

/// What to do about `hold` when the state is `protection` at `now` (seconds since the epoch).
/// `starting`: the first state the app has seen since it started.
#[must_use]
pub fn due(protection: Protection, hold: Option<&Hold>, now: u64, starting: bool) -> Due {
    let deadline = hold.and_then(|h| h.paused_until);
    match (protection, deadline) {
        (Protection::Paused, Some(until)) if until > now + PAUSE_LONGEST * 60 => Due::Shorten {
            paused_until: now + PAUSE_LONGEST * 60,
        },
        (Protection::Paused, Some(until)) if until > now => Due::Wait,
        (Protection::Paused, Some(_)) => Due::EndPaused { late: starting },
        (Protection::Paused, None) if starting => Due::EndPaused { late: true },
        (Protection::Paused, None) => Due::Adopt {
            paused_until: now + PAUSE_DEFAULT * 60,
        },
        (Protection::Locked, _) if hold.is_some_and(|h| h.screen_lock) => Due::Wait,
        (_, _) if hold.is_some() => Due::Forget,
        _ => Due::Wait,
    }
}
