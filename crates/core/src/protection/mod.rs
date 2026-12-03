//! The protection states of the glossary (Protected, Locked, Paused, Custom), derived from the
//! daemon's two parameters, and the parameter changes that move from one to another.
//!
//! A state is never stored by the daemon: it restarts with its configured values. The app calls
//! the values it found when it connected the *baseline*, and Protected means "the baseline", as long
//! as the baseline lets no unknown device in. Leaving Locked or Paused goes back to the baseline,
//! not to hard-coded values.

mod hold;
#[cfg(test)]
mod tests;

pub use hold::{
    Hold, PAUSE_CHOICES, PAUSE_DEFAULT, baseline_after_restart, held_values, hold_for,
    pause_minutes, values_of,
};

use crate::daemon::{Daemon, Device, DeviceTarget, Error, InsertedDevicePolicy, Parameter};
use crate::devices::lockout_names;
use crate::guard::{self, Lockout};
use crate::protect::{Tightener, protective};
use crate::text::Message;

/// The daemon's `InsertedDevicePolicy` and `ImplicitPolicyTarget` at one moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Values {
    pub inserted: InsertedDevicePolicy,
    pub implicit: DeviceTarget,
}

impl Values {
    /// `USBGuard`'s defaults: the policy decides, unknown devices are blocked.
    pub const DEFAULT: Self = Self {
        inserted: InsertedDevicePolicy::ApplyPolicy,
        implicit: DeviceTarget::Block,
    };

    /// These values with one parameter changed.
    #[must_use]
    pub const fn with(self, change: Parameter) -> Self {
        match change {
            Parameter::InsertedDevicePolicy(inserted) => Self { inserted, ..self },
            Parameter::ImplicitPolicyTarget(implicit) => Self { implicit, ..self },
        }
    }
}

/// The state of the computer as a whole (glossary: protection states).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Protection {
    /// The baseline, which blocks a device no rule matches.
    Protected,
    /// `InsertedDevicePolicy=block` on top of the baseline: every device plugged in is blocked.
    Locked,
    /// `ImplicitPolicyTarget=allow` on top of the baseline: a device no rule matches is allowed.
    Paused,
    /// Anything else, including a baseline that allows unknown devices.
    Custom,
}

impl Protection {
    /// A stable name for the QML: no UI text (ADR 0006).
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Protected => "protected",
            Self::Locked => "locked",
            Self::Paused => "paused",
            Self::Custom => "custom",
        }
    }

    /// The state [`Protection::key`] names.
    #[must_use]
    pub fn from_key(key: &str) -> Option<Self> {
        [Self::Protected, Self::Locked, Self::Paused, Self::Custom]
            .into_iter()
            .find(|state| state.key() == key)
    }

    /// Whether `baseline` blocks unknown devices, so that Protected can be reached: a baseline that
    /// allows them is Custom whatever the daemon runs, and asking for Protected changes nothing.
    #[must_use]
    pub fn baseline_guarded(baseline: Values) -> bool {
        baseline.implicit != DeviceTarget::Allow
    }

    /// The state `now` is in, against the `baseline`.
    #[must_use]
    pub fn of(now: Values, baseline: Values) -> Self {
        if !Self::baseline_guarded(baseline) {
            Self::Custom
        } else if now == baseline {
            Self::Protected
        } else if now.inserted == baseline.inserted && now.implicit == DeviceTarget::Allow {
            Self::Paused
        } else if now.implicit == baseline.implicit && now.inserted == InsertedDevicePolicy::Block {
            Self::Locked
        } else {
            Self::Custom
        }
    }
}

/// A state the user can ask for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Wanted {
    Protected,
    Locked,
    Paused,
}

impl Wanted {
    /// A stable name for the QML: no UI text.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Protected => "protected",
            Self::Locked => "locked",
            Self::Paused => "paused",
        }
    }

    /// The state [`Wanted::key`] names.
    #[must_use]
    pub fn from_key(key: &str) -> Option<Self> {
        [Self::Protected, Self::Locked, Self::Paused]
            .into_iter()
            .find(|wanted| wanted.key() == key)
    }

    /// The values this state has over `baseline`.
    #[must_use]
    pub const fn values(self, baseline: Values) -> Values {
        match self {
            Self::Protected => baseline,
            Self::Locked => Values {
                inserted: InsertedDevicePolicy::Block,
                ..baseline
            },
            Self::Paused => Values {
                implicit: DeviceTarget::Allow,
                ..baseline
            },
        }
    }
}

/// The parameter changes that take the daemon from `now` to `wanted`, in the order to make them:
/// `ImplicitPolicyTarget` first when it tightens, so leaving Locked never happens while unknown
/// devices are allowed (and the helper of ADR 0007 can make both); last when it loosens.
#[must_use]
pub fn steps(now: Values, baseline: Values, wanted: Wanted) -> Vec<Parameter> {
    let target = wanted.values(baseline);
    let implicit = (now.implicit != target.implicit)
        .then_some(Parameter::ImplicitPolicyTarget(target.implicit));
    let inserted = (now.inserted != target.inserted)
        .then_some(Parameter::InsertedDevicePolicy(target.inserted));
    if target.implicit == DeviceTarget::Allow {
        inserted.into_iter().chain(implicit).collect()
    } else {
        implicit.into_iter().chain(inserted).collect()
    }
}

/// One request to change the state. `ticket` is the caller's own number for it, echoed back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub ticket: u64,
    pub wanted: Wanted,
    /// The user has seen the lock-out warning for Locked and wants it anyway.
    pub confirmed: bool,
    /// Nobody can answer a password prompt (a timer, the screen lock): only the helper may be used.
    pub unattended: bool,
    /// Only run the lock-out guard: change nothing, answer [`Outcome::NeedsConfirmation`] or
    /// [`Outcome::Done`].
    pub check_only: bool,
}

/// How a [`Request`] ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Done,
    /// Nothing was changed: Locked would block every input device the next time it is enumerated.
    /// Ask and send the request again with `confirmed`. `names` as the device list names them.
    NeedsConfirmation {
        lockout: Lockout,
        names: Vec<String>,
    },
    /// Nothing was changed: the request is unattended and a change needs a prompt, or the helper
    /// that makes it without one is not installed or refused.
    NoHelper,
    /// A call failed; the changes before it stay made.
    Failed(Error),
    /// Another request is still running.
    Busy,
}

impl Outcome {
    /// A stable name for the QML.
    #[must_use]
    pub const fn key(&self) -> &'static str {
        match self {
            Self::Done => "done",
            Self::NeedsConfirmation { .. } => "confirm",
            Self::NoHelper => "noHelper",
            Self::Failed(Error::NotAuthorized) => "denied",
            Self::Failed(Error::NotRunning | Error::NotReady) => "notRunning",
            Self::Failed(_) => "error",
            Self::Busy => "busy",
        }
    }

    /// The system's own words for what went wrong, for the outcomes that have any.
    #[must_use]
    pub fn detail(&self) -> String {
        match self {
            Self::Failed(error) => Message::explain(error),
            _ => String::new(),
        }
    }

    /// The input devices the guard names, for the outcome that asks first; none for the others.
    #[must_use]
    pub fn names(&self) -> &[String] {
        match self {
            Self::NeedsConfirmation { names, .. } => names,
            _ => &[],
        }
    }
}

/// What the session asks of the Helper beside the parameter changes of [`perform`] (ADR 0025).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HelperCall {
    /// Paused for this many minutes, behind the Helper's own password prompt.
    Pause(u64),
    /// End Paused now.
    EndPaused,
    /// Locked while the screen is locked.
    LockForScreen,
    /// Leave the Locked of `LockForScreen`.
    UnlockForScreen,
}

/// Makes `call` through `helper`, the daemon's values being `now` (as just read) against
/// `baseline`. Paused leaves Locked first as [`perform`] would, a protective change through the
/// helper and else the daemon's prompt, then the Helper sets `ImplicitPolicyTarget=allow` behind
/// its own prompt: never the daemon's, and never unattended. The other calls never prompt.
pub async fn through_helper<D: Daemon, T: Tightener>(
    daemon: &D,
    helper: Option<&T>,
    (now, baseline): (Values, Values),
    request: &Request,
    call: HelperCall,
) -> Outcome {
    let Some(helper) = helper else {
        return Outcome::NoHelper;
    };
    let result = match call {
        HelperCall::Pause(minutes) => {
            if request.unattended {
                return Outcome::NoHelper;
            }
            let mut current = now;
            for step in steps(now, baseline, Wanted::Paused) {
                if matches!(step, Parameter::ImplicitPolicyTarget(_)) {
                    continue;
                }
                let through = if protective(step, current.implicit) {
                    helper.set(step).await
                } else {
                    Err(Error::NotAuthorized)
                };
                match through {
                    Ok(_) => {}
                    Err(_) => {
                        if let Err(error) = daemon.set_parameter(step).await {
                            return Outcome::Failed(error);
                        }
                    }
                }
                current = current.with(step);
            }
            helper.pause(minutes).await.map(|_| ())
        }
        HelperCall::EndPaused => helper.end_paused().await,
        HelperCall::LockForScreen => helper.lock_for_screen().await,
        HelperCall::UnlockForScreen => helper.unlock_for_screen().await,
    };
    match result {
        Ok(()) => Outcome::Done,
        Err(error) => Outcome::Failed(error),
    }
}

/// Moves the daemon from `now` (its values as just read, not as last heard) to `request.wanted`:
/// each change that is protective goes through `helper` (no prompt), the others to the daemon (a
/// prompt), except unattended, where they stop the request. When the helper fails an attended
/// change, the daemon gets it.
pub async fn perform<D: Daemon, T: Tightener>(
    daemon: &D,
    helper: Option<&T>,
    devices: &[Device],
    now: Values,
    baseline: Values,
    request: &Request,
    other_inputs: usize,
) -> Outcome {
    if request.wanted == Wanted::Locked
        && !request.confirmed
        && now.inserted != InsertedDevicePolicy::Block
    {
        // Locked blocks every device as it appears, as a rule set that allows nothing would
        if let Some(lockout) = guard::after_rules(devices, &[], DeviceTarget::Block, other_inputs) {
            let names = lockout_names(devices, &lockout);
            return Outcome::NeedsConfirmation { lockout, names };
        }
    }
    if request.check_only {
        return Outcome::Done;
    }
    let mut current = now;
    for step in steps(now, baseline, request.wanted) {
        let tighten = protective(step, current.implicit);
        let through_helper = match helper {
            Some(helper) if tighten => helper.set(step).await,
            _ => Err(Error::NotAuthorized),
        };
        let result = match through_helper {
            Ok(old) => Ok(old),
            Err(_) if request.unattended => return Outcome::NoHelper,
            Err(_) => daemon.set_parameter(step).await,
        };
        match result {
            Ok(_) => current = current.with(step),
            Err(error) => return Outcome::Failed(error),
        }
    }
    Outcome::Done
}
