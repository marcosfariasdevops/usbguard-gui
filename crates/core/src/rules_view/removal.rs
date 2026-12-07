//! Delete, as the calls it makes and what becomes of each.
//!
//! The daemon numbers rules by their place in the policy, and the page's list can be old (the policy
//! has no signals), so a removal carries the text of the rule the user saw and is only done when the
//! daemon still lists that rule under that number. The lock-out guard looks at the rule set without
//! the rule before anything is removed.

use crate::daemon::{Daemon, Device, DeviceTarget, Error, Parameter, ParameterName, RuleId};
use crate::devices::actions::lockout_names;
use crate::guard::{self, Certainty, Lockout};
use crate::text::{Message, Tone};

/// One request to delete a rule. `ticket` is the caller's own number for it, echoed back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Removal {
    pub ticket: u64,
    pub id: RuleId,
    /// The rule's text as the list showed it, to be sure the daemon's rule `id` is still that one.
    pub text: String,
    /// The user has seen the lock-out warning and wants it anyway.
    pub confirmed: bool,
}

/// How a [`Removal`] ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RemoveOutcome {
    Done,
    /// Nothing was changed: without this rule no input device is certain to work the next time it
    /// is enumerated. Ask the user and send the request again with `confirmed`. `names` are the
    /// devices that would stop working, as the list names them.
    NeedsConfirmation {
        lockout: Lockout,
        names: Vec<String>,
    },
    /// The daemon no longer has this rule under this number (someone changed the policy since the
    /// list was made): nothing was changed, and the list is being made again.
    Changed,
    /// Another request is still running.
    Busy,
    /// A call failed; nothing was removed.
    Failed(Error),
}

/// A stable name for a failed call, for the logs: no UI text.
pub(super) const fn error_key(error: &Error) -> &'static str {
    match error {
        Error::NotAuthorized => "denied",
        Error::NotRunning | Error::NotReady => "notRunning",
        _ => "error",
    }
}

impl RemoveOutcome {
    /// A stable name for the logs: no UI text. A frontend matches the enum, not this.
    #[must_use]
    pub const fn key(&self) -> &'static str {
        match self {
            Self::Done => "done",
            Self::NeedsConfirmation { lockout, .. } => match lockout.certainty {
                Certainty::Certain => "confirmCertain",
                Certainty::Possible => "confirmPossible",
            },
            Self::Changed => "changed",
            Self::Busy => "busy",
            Self::Failed(error) => error_key(error),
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

    /// How grave what [`Message::removal_outcome`] says of it is: a call that failed is an error, a rule that changed
    /// meanwhile a warning. The outcomes that say nothing are news.
    #[must_use]
    pub const fn tone(&self) -> Tone {
        match self {
            Self::Done | Self::NeedsConfirmation { .. } | Self::Busy => Tone::Information,
            Self::Changed => Tone::Warning,
            Self::Failed(_) => Tone::Error,
        }
    }
}

/// Does what `removal` asks against `daemon`. `devices` are the connected devices, for the guard;
/// `other_inputs` is how many input devices outside `USBGuard`'s view keep working.
///
/// A rule this client cannot read is deleted like any other; the guard cannot evaluate it, so it
/// counts the rule set without it as if the rule were not there.
pub async fn perform_removal<D: Daemon>(
    daemon: &D,
    devices: &[Device],
    removal: &Removal,
    other_inputs: usize,
) -> RemoveOutcome {
    let lines = match daemon.list_rule_lines(None).await {
        Ok(lines) => lines,
        Err(error) => return RemoveOutcome::Failed(error),
    };
    if !lines
        .iter()
        .any(|l| l.id == removal.id && l.text == removal.text)
    {
        return RemoveOutcome::Changed;
    }
    if !removal.confirmed {
        let implicit = match daemon
            .get_parameter(ParameterName::ImplicitPolicyTarget)
            .await
        {
            Ok(Parameter::ImplicitPolicyTarget(target)) => target,
            Ok(Parameter::InsertedDevicePolicy(_)) => DeviceTarget::Block,
            Err(error) => return RemoveOutcome::Failed(error),
        };
        let left: Vec<_> = lines
            .iter()
            .filter(|l| l.id != removal.id)
            .filter_map(|l| l.rule.clone().ok())
            .collect();
        if let Some(lockout) = guard::after_rules(devices, &left, implicit, other_inputs) {
            let names = lockout_names(devices, &lockout);
            return RemoveOutcome::NeedsConfirmation { lockout, names };
        }
    }
    match daemon.remove_rule(removal.id).await {
        Ok(()) => RemoveOutcome::Done,
        Err(error) => RemoveOutcome::Failed(error),
    }
}
