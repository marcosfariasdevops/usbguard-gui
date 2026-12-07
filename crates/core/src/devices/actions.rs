//! The three things the user does to a device, as the calls they make (glossary: Allow, Block, Allow
//! always) and what becomes of each call that fails.
//!
//! Each write is its own password prompt (ADR 0004). A denial stops the sequence where it is, and
//! the [`Outcome`] says whether the first write of a sequence had already gone through.

use super::row::Row;
use super::text::{LIMIT, sanitize};
use super::usb_ids::UsbIds;
use crate::daemon::{
    Daemon, Device, DeviceHandle, DeviceTarget, Error, PolicyRule, Position, RuleId,
};
use crate::guard::{self, Certainty, Lockout, Subject, Verdict};
use crate::policy::{Options, ViaPort, rule_for};
use crate::rule::{AttributeKind, Target};
use crate::text::Tone;

/// What the user chose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Let the device work now; no rule is written.
    Allow,
    /// Keep it from working, now and next time: the daemon writes a block rule.
    Block,
    /// Add a rule that allows it, then allow it now. The rule matches in any port unless
    /// `only_port`.
    AllowAlways { only_port: bool },
}

/// One request to act on a device. `ticket` is the caller's own number for it, echoed back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub ticket: u64,
    pub device: DeviceHandle,
    pub action: Action,
    /// The user has seen the lock-out warning for a Block and wants it anyway.
    pub confirmed: bool,
}

/// How a [`Request`] ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Done,
    /// Nothing was changed: Block would leave no input device that is certain to work. Ask the user
    /// and send the request again with `confirmed`. `names` are the devices that would stop working,
    /// as the list names them.
    NeedsConfirmation {
        lockout: Lockout,
        names: Vec<String>,
    },
    /// The device is no longer connected (or the daemon restarted): nothing was changed.
    Gone,
    /// Another request is still running.
    Busy,
    /// A call failed. `policy_changed`: Allow always had already written its rule (or removed the
    /// one that blocked the device) before the failure, so the device is unchanged but the policy is not.
    Failed {
        error: Error,
        policy_changed: bool,
    },
    /// Allow always wrote its rule and allowed the device now, but an earlier rule that is not about
    /// this device alone still blocks it, so the next time it is plugged in it is blocked again.
    Shadowed,
}

impl Outcome {
    /// A stable name for the logs: no UI text. A frontend matches the enum, not this.
    #[must_use]
    pub const fn key(&self) -> &'static str {
        match self {
            Self::Done => "done",
            Self::NeedsConfirmation { lockout, .. } => match lockout.certainty {
                Certainty::Certain => "confirmCertain",
                Certainty::Possible => "confirmPossible",
            },
            Self::Gone => "gone",
            Self::Busy => "busy",
            Self::Shadowed => "shadowed",
            Self::Failed {
                error: Error::NotAuthorized,
                ..
            } => "denied",
            Self::Failed {
                error: Error::NotRunning | Error::NotReady,
                ..
            } => "notRunning",
            Self::Failed { .. } => "error",
        }
    }

    /// The devices Block would leave no working input for, for the outcome that asks first; none for
    /// the others.
    #[must_use]
    pub fn names(&self) -> &[String] {
        match self {
            Self::NeedsConfirmation { names, .. } => names,
            _ => &[],
        }
    }

    /// How grave what [`crate::text::Message::device_outcome`] says of it is ([`Tone`] has the rule): a device that is gone or
    /// still blocked by an earlier rule, a change not started while another one runs and a refused password prompt
    /// that changed nothing are a warning; a refusal after Allow always's rule was written, and any other call
    /// that failed, an error. The outcomes that say nothing are news.
    #[must_use]
    pub const fn tone(&self) -> Tone {
        match self {
            Self::Done | Self::NeedsConfirmation { .. } => Tone::Information,
            Self::Gone
            | Self::Shadowed
            | Self::Busy
            | Self::Failed {
                error: Error::NotAuthorized,
                policy_changed: false,
            } => Tone::Warning,
            Self::Failed { .. } => Tone::Error,
        }
    }

    const fn failed(error: Error) -> Self {
        Self::Failed {
            error,
            policy_changed: false,
        }
    }
}

/// Does what `request` asks against `daemon`. `devices` is the current list (for the guard and for
/// the device's own rule); `other_inputs` is how many input devices outside `USBGuard`'s view (built-in,
/// Bluetooth) keep working, which the guard counts as remaining.
pub async fn perform<D: Daemon>(
    daemon: &D,
    devices: &[Device],
    request: &Request,
    other_inputs: usize,
) -> Outcome {
    let Some(device) = devices.iter().find(|d| d.handle == request.device) else {
        return Outcome::Gone;
    };
    match request.action {
        Action::Allow => settle(
            daemon
                .apply_device_policy(device.handle, DeviceTarget::Allow, false)
                .await,
            false,
        ),
        Action::Block => block(daemon, devices, device, request.confirmed, other_inputs).await,
        // the rule would be made from a description this app cannot read
        Action::AllowAlways { .. } if device.unreadable.is_some() => {
            device.unread_error().map_or(Outcome::Gone, Outcome::failed)
        }
        Action::AllowAlways { only_port } => allow_always(daemon, device, only_port).await,
    }
}

fn settle<T>(result: Result<T, Error>, policy_changed: bool) -> Outcome {
    match result {
        Ok(_) => Outcome::Done,
        Err(error) => Outcome::Failed {
            error,
            policy_changed,
        },
    }
}

async fn block<D: Daemon>(
    daemon: &D,
    devices: &[Device],
    device: &Device,
    confirmed: bool,
    other_inputs: usize,
) -> Outcome {
    if !confirmed
        && let Some(lockout) = guard::after_blocking(devices, &[device.handle], other_inputs)
    {
        let names = lockout_names(devices, &lockout);
        return Outcome::NeedsConfirmation { lockout, names };
    }
    settle(
        daemon
            .apply_device_policy(device.handle, DeviceTarget::Block, true)
            .await,
        false,
    )
}

/// The names the device list shows for the input devices `lockout` says would stop working.
#[must_use]
pub fn lockout_names(devices: &[Device], lockout: &Lockout) -> Vec<String> {
    let handles: Vec<DeviceHandle> = lockout.devices.iter().map(|at| at.device).collect();
    device_names(devices, &handles)
}

/// The names the device list shows for `handles`, in their order; a handle no device has is left out.
#[must_use]
pub fn device_names(devices: &[Device], handles: &[DeviceHandle]) -> Vec<String> {
    let ids = UsbIds::default();
    handles
        .iter()
        .filter_map(|handle| devices.iter().find(|d| d.handle == *handle))
        .map(|d| sanitize(Row::new(d, &ids).label(), LIMIT))
        .collect()
}

/// What Allow always does to the policy. Policy is first match wins, so the new rule has to come
/// before a block rule that already matches the device, and is not needed when an allow rule already
/// decides it. A `match` or `device` rule that applies counts as a block rule here: the daemon
/// takes the first rule that applies whatever its target, cannot apply those two and rejects the
/// device (see [`crate::guard`]).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Placement {
    /// An allow rule already decides it: write nothing.
    Present,
    At(Position),
    /// A block rule about this device alone (it names its hash) decides it and is the first rule, so
    /// nothing can go before it: remove it, then add the rule last.
    ReplacingBlock(RuleId),
    /// A broader block rule is the first rule: the rule goes last and the block still wins.
    Shadowed,
}

fn placement(rules: &[PolicyRule], device: &Device) -> Placement {
    let subject = Subject::from_rule(&device.rule);
    let deciding = rules
        .iter()
        .position(|r| guard::applies(&r.rule, &subject) == Verdict::Yes);
    match deciding {
        None => Placement::At(Position::Last),
        Some(at) if rules[at].rule.target() == Target::Allow => Placement::Present,
        // why: the daemon's policy refuses a rule at the very start of the policy
        Some(0) if rules[0].rule.attribute(AttributeKind::Hash).is_some() => {
            Placement::ReplacingBlock(rules[0].id)
        }
        Some(0) => Placement::Shadowed,
        Some(at) => Placement::At(Position::After(rules[at - 1].id)),
    }
}

async fn allow_always<D: Daemon>(daemon: &D, device: &Device, only_port: bool) -> Outcome {
    let options = Options {
        via_port: if only_port {
            ViaPort::Always
        } else {
            ViaPort::Never
        },
    };
    let (rule, _) = rule_for(device, options);
    let placement_kept = match daemon.list_rules(None).await {
        Ok(rules) => placement(&rules, device),
        Err(error) => return Outcome::failed(error),
    };
    let mut policy_changed = false;
    let position = match placement_kept {
        Placement::Present => None,
        Placement::At(position) => Some(position),
        Placement::Shadowed | Placement::ReplacingBlock(_) => Some(Position::Last),
    };
    if let Placement::ReplacingBlock(id) = placement_kept {
        if let Err(error) = daemon.remove_rule(id).await {
            return Outcome::failed(error);
        }
        policy_changed = true;
    }
    if let Some(position) = position {
        if let Err(error) = daemon.append_rule(&rule, position, false).await {
            return Outcome::Failed {
                error,
                policy_changed,
            };
        }
        policy_changed = true;
    }
    let outcome = settle(
        daemon
            .apply_device_policy(device.handle, DeviceTarget::Allow, false)
            .await,
        policy_changed,
    );
    if outcome == Outcome::Done && placement_kept == Placement::Shadowed {
        Outcome::Shadowed
    } else {
        outcome
    }
}
