//! What the app changed and has to undo (#13, #16): Paused ends on its own, Locked switched on by
//! the screen lock goes when it unlocks. The [`Hold`] is kept in the state file (ADR 0009) so a
//! Paused outlives neither the app nor its deadline.

use super::{Protection, Values};
use crate::daemon::{DeviceTarget, InsertedDevicePolicy, Parameter, ParameterName};
use crate::store::Hold;

/// The lengths Paused offers, in minutes. There is no "until resumed".
pub const PAUSE_CHOICES: [u64; 3] = [5, 15, 60];
/// The one chosen unless the user picks another, and the one a Paused made elsewhere gets.
pub const PAUSE_DEFAULT: u64 = 15;

/// The hold for going back to `baseline` later: until `paused_until` (seconds since the epoch)
/// for Paused, at unlock for the screen lock.
#[must_use]
pub fn hold_for(baseline: Values, paused_until: Option<u64>, screen_lock: bool) -> Hold {
    Hold {
        inserted: baseline.inserted.keyword().to_owned(),
        implicit: baseline.implicit.target().keyword().to_owned(),
        paused_until,
        screen_lock,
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
    /// The hold no longer applies (the state moved on, or the daemon restarted): forget it.
    Forget,
}

/// What to do about `hold` when the state is `protection` at `now` (seconds since the epoch).
/// `starting`: the first state the app has seen since it started.
#[must_use]
pub fn due(protection: Protection, hold: Option<&Hold>, now: u64, starting: bool) -> Due {
    let deadline = hold.and_then(|h| h.paused_until);
    match (protection, deadline) {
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
