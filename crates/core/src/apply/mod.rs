//! Moving the live policy from one rule set to another, safely.
//!
//! The daemon has no "replace the rules" call, only `appendRule` and `removeRule`, and each one
//! saves the rule file and is its own polkit prompt (ADR 0004). A crash or a refused prompt half
//! way would leave a mixed policy on disk, and an empty one with `ImplicitPolicyTarget=block` locks
//! the user out at the next boot. So a change goes through four steps:
//!
//! 1. read the live rules (the snapshot, "old") and write a [journal](Journal) of old and target;
//! 2. append the target's new rules, then remove the old ones that are not in the target;
//! 3. for each present device whose outcome changes, `applyDevicePolicy(permanent=false)`, so it
//!    takes effect now (the daemon does not re-evaluate connected devices when rules change). A
//!    device is authorized only when the rules also allow every hub it is behind, as the
//!    [guard](crate::guard::fates) counts them: at the next boot or re-plug a hub the rules do
//!    not allow is blocked and the kernel never enumerates what is behind it, so authorizing the
//!    device now would be a state the rules never give. Such a device is left as it is. A root
//!    hub holds nothing back;
//! 4. delete the journal.
//!
//! [`plan`] is the dry run: it reads, and tells the caller how many prompts the change costs
//! and which lock-outs the [guard] sees. [`apply`] does it. A journal left behind
//! (the app died, a prompt was refused, the daemon went away) is found with [`pending`] on the
//! next start and settled with [`resolve`]: put the old set back, or finish the target.
//!
//! # Order
//!
//! The daemon has no "insert first" ([`Position`] has no such variant): a rule goes after a given
//! rule or at the end. Reordering is therefore remove + append, and appended rules come last, so
//! the target's rules end up in the right order only if what is left of the old set comes before
//! them. The plan keeps the longest common prefix of the live rules and the target as they are,
//! appends the rest of the target after everything live, and then removes the live rules between
//! the prefix and the appended ones. During the change the policy is "old, then new": the first
//! match decides, so every device the old set decides is still decided by it, and one it does not
//! decide falls through to the new rules. There is never a moment with fewer allow rules than
//! either set, and the final order is exactly the target's. (A live tail that already ends with the
//! start of the target, as after an interrupted change, is kept too: only the missing rules are
//! appended.)
//!
//! Whether a live rule is one of the target's is asked the way the daemon keeps rules
//! ([`Rule::same_as`]): it lists a rule's attributes in its own order and drops the comment, so a
//! target rule written in another order or with a comment is the live rule it became, and is kept.
//!
//! # Interruptions
//!
//! A write that fails with [`NotAuthorized`](crate::daemon::Error::NotAuthorized) or
//! [`Refused`](crate::daemon::Error::Refused) did not happen. If it was the first, the policy is
//! untouched and the journal is deleted ([`Left::Unchanged`]). Any other failure, or a later one,
//! keeps the journal ([`Left::Interrupted`]) and [`pending`] says what is live: the old set, the
//! target or a mix. [`resolve`] then makes it exactly one of the two, with only the writes still
//! missing. Restoring the old set makes any temporary rule (`appendRule` with `temporary`) permanent.
//!
//! The lock-out guard runs on the set the change moves to, before any write; a change that would
//! leave no input device is refused ([`ApplyError::Lockout`]) unless [`Options::allow_lockout`].
//!
//! # One prompt, through the helper
//!
//! Where the helper is installed (ADR 0015), [`apply_through`] and [`resolve_through`] keep the
//! journal as above but hand the writes to it in one call ([`Helper::apply_rules`]), behind one
//! password prompt. The helper sends rule sets, not a plan: [`check`] is what it runs before polkit
//! may prompt (the sets parse and are within the caps, Paused is off, the live rules are the ones the
//! caller journaled, the plan computed here, the guard), [`recheck`] the same again after (the plan
//! must not have changed while the prompt was open), and
//! [`write()`] the writes, whose failure says whether anything was written.

// why: the root helper runs this module; a panic there is a denial of service
#![cfg_attr(not(test), deny(clippy::indexing_slicing))]

mod checked;
mod journal;
#[cfg(test)]
mod tests;

use std::fmt;

use crate::daemon::{
    Daemon, Device, DeviceHandle, DeviceTarget, Error, Parameter, ParameterName, PolicyRule,
    Position, Result, readable,
};
use crate::guard::{self, Fate, Lockout, Subject, Verdict};
use crate::rule::{Rule, Target, same_rules};

pub use checked::{Request, check, recheck, write};
pub use journal::{FILE_NAME, Journal, Store};

/// What the caller knows that the daemon does not, and what it has already confirmed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Options {
    /// Input devices that are not USB (built-in keyboards, Bluetooth), for the guard.
    pub other_inputs: usize,
    /// The user saw the lock-out and wants the change anyway.
    pub allow_lockout: bool,
    /// The helper writes the change, in one prompt ([`apply_through`]); only [`Plan::prompts`]
    /// reads it.
    pub through_helper: bool,
}

/// A present device the change authorizes or blocks right away.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeviceChange {
    pub device: DeviceHandle,
    pub target: DeviceTarget,
}

/// Which way to settle a journal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resolution {
    /// Make the live policy the old set again.
    RestoreOld,
    /// Make the live policy the target and update the devices.
    FinishTarget,
}

/// Why a device is left as it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// The rules allow the device, but not the hub it is plugged into (or a condition decides the
    /// hub), so the daemon never gets to it.
    BehindBlockedHub,
    /// A condition (`if`) that cannot be evaluated here decides it.
    Condition,
    /// The first rule that applies is a `match` or `device` rule, which the daemon cannot apply.
    Unapplicable,
}

/// A device [`Plan::undetermined`] leaves as it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Held {
    pub device: DeviceHandle,
    pub why: Why,
}

/// What a change would do, from reads only.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    /// Rules to append, in order, after the last rule.
    pub append: Vec<Rule>,
    /// Live rules to remove, after the appends.
    pub remove: Vec<PolicyRule>,
    /// Devices to authorize or block now: allows first.
    pub devices: Vec<DeviceChange>,
    /// Devices left as they are, each with the reason ([`Why`]): the rules allow it but not the hub
    /// it is plugged into, a condition (`if`) that cannot be evaluated here decides it, or the
    /// first rule that applies is a `match` or `device` rule, which the daemon cannot apply.
    pub undetermined: Vec<Held>,
    /// What the new set does at the next enumeration (re-plug, resume, boot).
    pub lockout: Option<Lockout>,
    /// What blocking `devices` does right now.
    pub lockout_now: Option<Lockout>,
    /// From [`Options::through_helper`].
    pub through_helper: bool,
}

impl Plan {
    /// How many writes the change takes.
    #[must_use]
    pub const fn writes(&self) -> usize {
        self.append.len() + self.remove.len() + self.devices.len()
    }

    /// How many polkit prompts the change costs: one through the helper, else every write is its
    /// own `auth_admin` prompt. None when there is nothing to write.
    #[must_use]
    pub const fn prompts(&self) -> usize {
        match self.writes() {
            0 => 0,
            _ if self.through_helper => 1,
            writes => writes,
        }
    }

    /// Whether there is nothing to write.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.writes() == 0
    }

    /// The lock-out that stops the change unless the caller overrides it. A plan with nothing to
    /// write has none: it changes nothing.
    #[must_use]
    pub fn lockout_to_confirm(&self) -> Option<&Lockout> {
        if self.is_empty() {
            return None;
        }
        self.lockout.as_ref().or(self.lockout_now.as_ref())
    }
}

/// What a change did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    /// Writes issued, each one a polkit prompt (a refused one counts: the user was asked).
    pub prompts: usize,
    pub appended: usize,
    pub removed: usize,
    /// Devices authorized or blocked now.
    pub devices_updated: usize,
    /// Devices that were unplugged before their turn.
    pub devices_gone: Vec<DeviceHandle>,
}

impl Outcome {
    const fn changed(&self) -> bool {
        self.appended + self.removed + self.devices_updated > 0
    }

    /// Whether nothing was written and nobody was prompted: the change had nothing to do, so the
    /// Helper was not called.
    #[must_use]
    pub const fn wrote_nothing(&self) -> bool {
        self.prompts == 0 && !self.changed()
    }
}

/// What a failed change left behind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Left {
    /// Nothing changed and the journal is gone.
    Unchanged,
    /// The journal is kept: call [`pending`] and [`resolve`] (now, or at the next start).
    Interrupted,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ApplyError {
    /// The change would leave no input device and the caller did not override it. Nothing changed.
    Lockout(Lockout),
    /// An earlier change left a journal: settle it with [`resolve`] first. Nothing changed.
    Pending,
    /// The journal could not be read, written or deleted (the message names the file).
    Journal(String),
    /// A call to the daemon failed.
    Daemon {
        cause: Error,
        left: Left,
        /// Writes issued before it failed.
        prompts: usize,
    },
    /// The daemon refused to append this rule ([`Error::Refused`] from `appendRule`), with its
    /// reason. What is left is as for [`ApplyError::Daemon`].
    Rejected {
        rule: Rule,
        reason: String,
        left: Left,
        prompts: usize,
    },
}

impl ApplyError {
    /// The failure of a write: [`ApplyError::Rejected`] when the daemon refused the rule `rule`
    /// being appended, else [`ApplyError::Daemon`].
    pub(crate) fn of_write(failed: Failed, left: Left, prompts: usize) -> Self {
        match failed {
            Failed {
                cause: Error::Refused(reason),
                rule: Some(rule),
            } => Self::Rejected {
                rule,
                reason,
                left,
                prompts,
            },
            Failed { cause, .. } => Self::Daemon {
                cause,
                left,
                prompts,
            },
        }
    }

    /// What the change left, for the failures that reached the daemon.
    #[must_use]
    pub const fn left(&self) -> Option<Left> {
        match self {
            Self::Daemon { left, .. } | Self::Rejected { left, .. } => Some(*left),
            _ => None,
        }
    }
}

/// A write that failed: the daemon's error and, for an append, the rule it was given.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Failed {
    pub(crate) cause: Error,
    pub(crate) rule: Option<Rule>,
}

impl From<Error> for Failed {
    fn from(cause: Error) -> Self {
        Self { cause, rule: None }
    }
}

impl fmt::Display for ApplyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Lockout(_) => f.write_str("the change would leave no working input device"),
            Self::Pending => f.write_str("an earlier rule change was left unfinished"),
            Self::Journal(why) => write!(f, "the change journal failed: {why}"),
            Self::Daemon { cause, left, .. } => match left {
                Left::Unchanged => write!(f, "{cause}; the policy is unchanged"),
                Left::Interrupted => write!(f, "{cause}; the change was left unfinished"),
            },
            Self::Rejected {
                rule, reason, left, ..
            } => match left {
                Left::Unchanged => write!(
                    f,
                    "the daemon rejected the rule `{rule}`: {reason}; the policy is unchanged"
                ),
                Left::Interrupted => write!(
                    f,
                    "the daemon rejected the rule `{rule}`: {reason}; the change was left unfinished"
                ),
            },
        }
    }
}

impl std::error::Error for ApplyError {}

/// How the live rules compare with a journal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Live {
    /// The journal's old set, rule for rule ([`Rule::same_as`]).
    Old,
    /// The journal's target, rule for rule: the daemon lists a rule in its own attribute order and
    /// without its comment, and that is still the target.
    Target,
    /// Neither.
    Mixed,
}

/// A journal left behind and what is live now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pending {
    pub journal: Journal,
    pub live: Live,
}

struct Snapshot {
    live: Vec<PolicyRule>,
    devices: Vec<Device>,
    implicit: DeviceTarget,
}

async fn snapshot<D: Daemon>(daemon: &D) -> Result<Snapshot> {
    let live = daemon.list_rules(None).await?;
    let mut devices = readable(daemon.list_devices(&Rule::new(Target::Match)).await?)?;
    devices.sort_by_key(|d| d.handle);
    let implicit = match daemon
        .get_parameter(ParameterName::ImplicitPolicyTarget)
        .await?
    {
        Parameter::ImplicitPolicyTarget(target) => target,
        Parameter::InsertedDevicePolicy(_) => {
            return Err(Error::Incompatible(
                "ImplicitPolicyTarget came back as another parameter".to_owned(),
            ));
        }
    };
    Ok(Snapshot {
        live,
        devices,
        implicit,
    })
}

fn unchanged(cause: Error) -> ApplyError {
    ApplyError::Daemon {
        cause,
        left: Left::Unchanged,
        prompts: 0,
    }
}

/// What the rules decide for a device on its own, or `None` when a condition makes it
/// unknowable offline. The hubs it is behind are not looked at here: [`compute`] holds back an
/// allow the rules do not give them too.
///
/// `None` too when the first rule that applies is a `match` or `device` rule. The daemon takes
/// that rule (`RuleSet::getFirstMatchingRule` does not look at the target) and then fails to
/// apply it, so at the next plug the device is rejected: the plan must not allow it now.
/// It does not block it either, since the rules name no target for it; the device stays as it
/// is and the [guard](crate::guard) counts it as lost.
fn decision(
    device: &Device,
    rules: &[Rule],
    implicit: DeviceTarget,
) -> std::result::Result<DeviceTarget, Why> {
    let subject = Subject::from_rule(&device.rule);
    for rule in rules {
        match guard::applies(rule, &subject) {
            Verdict::No => {}
            Verdict::Yes => {
                return DeviceTarget::from_target(rule.target()).ok_or(Why::Unapplicable);
            }
            Verdict::Maybe => return Err(Why::Condition),
        }
    }
    Ok(implicit)
}

/// The rules to remove and append to turn `live` into `to`, appends first (see the module
/// documentation for why the order holds). A live rule is the one wanted when the daemon would
/// keep both as the same rule ([`Rule::key`]): it lists a rule's attributes in its own order and
/// without the comment, so a rule written another way is not written again.
fn steps(live: &[PolicyRule], to: &[Rule]) -> (Vec<PolicyRule>, Vec<Rule>) {
    let live_keys: Vec<String> = live.iter().map(|l| l.rule.key()).collect();
    let to_keys: Vec<String> = to.iter().map(Rule::key).collect();
    let prefix = live_keys
        .iter()
        .zip(&to_keys)
        .take_while(|(l, t)| l == t)
        .count();
    let tail = live_keys.get(prefix..).unwrap_or_default();
    let wanted = to_keys.get(prefix..).unwrap_or_default();
    let kept = (0..=tail.len().min(wanted.len()))
        .rev()
        .find(|&j| tail.get(tail.len() - j..) == wanted.get(..j))
        .unwrap_or(0);
    (
        live.get(prefix..live.len() - kept)
            .unwrap_or_default()
            .to_vec(),
        to.get(prefix + kept..).unwrap_or_default().to_vec(),
    )
}

fn compute(
    snapshot: &Snapshot,
    journal: &Journal,
    resolution: Resolution,
    options: Options,
) -> Plan {
    let to = match resolution {
        Resolution::FinishTarget => &journal.target,
        Resolution::RestoreOld => &journal.old,
    };
    let (remove, append) = steps(&snapshot.live, to);
    let (mut devices, mut undetermined) = (Vec::new(), Vec::new());
    let fates = guard::fates(&snapshot.devices, to, snapshot.implicit);
    for (device, reached) in snapshot.devices.iter().zip(fates) {
        let before = decision(device, &journal.old, snapshot.implicit);
        let after = decision(device, &journal.target, snapshot.implicit);
        let (Ok(before), Ok(after)) = (before, after) else {
            undetermined.push(Held {
                device: device.handle,
                why: after.err().or(before.err()).unwrap_or(Why::Condition),
            });
            continue;
        };
        let wanted = if resolution == Resolution::FinishTarget {
            after
        } else {
            before
        };
        // why: an allow here is certain, so a fate that is not Stays comes from a hub in the way
        // that the rules block or a condition decides; the device is not reached, so it is not
        // authorized (the module documentation, step 3). Checked before the shortcut below: a
        // blocked device the old and the new rules both allow stays blocked all the same.
        if wanted == DeviceTarget::Allow && device.target != wanted && reached != Fate::Stays {
            undetermined.push(Held {
                device: device.handle,
                why: if reached == Fate::Unsure {
                    Why::Condition
                } else {
                    Why::BehindBlockedHub
                },
            });
            continue;
        }
        if before == after || device.target == wanted {
            continue;
        }
        devices.push(DeviceChange {
            device: device.handle,
            target: wanted,
        });
    }
    // why: authorize before blocking, so a replacement works before the device it replaces stops
    devices.sort_by_key(|c| c.target != DeviceTarget::Allow);
    let blocked: Vec<DeviceHandle> = devices
        .iter()
        .filter(|c| c.target != DeviceTarget::Allow)
        .map(|c| c.device)
        .collect();
    Plan {
        append,
        remove,
        lockout: guard::after_rules(
            &snapshot.devices,
            to,
            snapshot.implicit,
            options.other_inputs,
        ),
        lockout_now: if blocked.is_empty() {
            None
        } else {
            guard::after_blocking(&snapshot.devices, &blocked, options.other_inputs)
        },
        devices,
        undetermined,
        through_helper: options.through_helper,
    }
}

/// The dry run of [`apply`]: what moving the live policy to `target` would write, with no write.
///
/// # Errors
/// What the reads fail with.
pub async fn plan<D: Daemon>(daemon: &D, target: &[Rule], options: Options) -> Result<Plan> {
    Ok(journal_and_plan(daemon, target, options).await?.1)
}

async fn journal_and_plan<D: Daemon>(
    daemon: &D,
    target: &[Rule],
    options: Options,
) -> Result<(Journal, Plan)> {
    let snapshot = snapshot(daemon).await?;
    let journal = Journal {
        old: snapshot.live.iter().map(|r| r.rule.clone()).collect(),
        target: target.to_vec(),
    };
    let plan = compute(&snapshot, &journal, Resolution::FinishTarget, options);
    Ok((journal, plan))
}

/// Moves the live policy to `target`, in the steps of the module documentation.
///
/// # Errors
/// [`ApplyError::Pending`] while a journal is left from an earlier change;
/// [`ApplyError::Lockout`] (before any write) unless [`Options::allow_lockout`];
/// [`ApplyError::Journal`]; [`ApplyError::Daemon`], whose [`Left`] says whether to reconcile.
pub async fn apply<D: Daemon>(
    daemon: &D,
    store: &Store,
    target: &[Rule],
    options: Options,
) -> std::result::Result<Outcome, ApplyError> {
    if store.read().map_err(ApplyError::Journal)?.is_some() {
        return Err(ApplyError::Pending);
    }
    let (journal, plan) = journal_and_plan(daemon, target, options)
        .await
        .map_err(unchanged)?;
    if let Some(lockout) = plan.lockout_to_confirm()
        && !options.allow_lockout
    {
        return Err(ApplyError::Lockout(lockout.clone()));
    }
    if plan.is_empty() {
        return Ok(Outcome::default());
    }
    store.write(&journal).map_err(ApplyError::Journal)?;
    run(daemon, store, &plan, true).await
}

/// The journal left by an interrupted change and what is live now, or `None` when there is none.
///
/// # Errors
/// [`ApplyError::Journal`] for an unreadable journal; [`ApplyError::Daemon`] when the live rules
/// cannot be read (ask again once the daemon is back).
pub async fn pending<D: Daemon>(
    daemon: &D,
    store: &Store,
) -> std::result::Result<Option<Pending>, ApplyError> {
    let Some(journal) = store.read().map_err(ApplyError::Journal)? else {
        return Ok(None);
    };
    let live = daemon
        .list_rules(None)
        .await
        .map_err(|cause| ApplyError::Daemon {
            cause,
            left: Left::Interrupted,
            prompts: 0,
        })?;
    let live_is = |set: &[Rule]| same_rules(live.iter().map(|r| &r.rule), set);
    let state = if live_is(&journal.old) {
        Live::Old
    } else if live_is(&journal.target) {
        Live::Target
    } else {
        Live::Mixed
    };
    Ok(Some(Pending {
        journal,
        live: state,
    }))
}

/// The dry run of [`resolve`].
///
/// # Errors
/// What the reads fail with.
pub async fn plan_resolution<D: Daemon>(
    daemon: &D,
    journal: &Journal,
    resolution: Resolution,
    options: Options,
) -> Result<Plan> {
    Ok(compute(
        &snapshot(daemon).await?,
        journal,
        resolution,
        options,
    ))
}

/// Settles a leftover journal: makes the live policy exactly the old set or exactly the target,
/// writing only what is missing, then deletes the journal. The guard runs on the set chosen.
/// A failure keeps the journal.
///
/// # Errors
/// As [`apply`], without [`ApplyError::Pending`].
pub async fn resolve<D: Daemon>(
    daemon: &D,
    store: &Store,
    journal: &Journal,
    resolution: Resolution,
    options: Options,
) -> std::result::Result<Outcome, ApplyError> {
    let plan = plan_resolution(daemon, journal, resolution, options)
        .await
        .map_err(|cause| ApplyError::Daemon {
            cause,
            left: Left::Interrupted,
            prompts: 0,
        })?;
    if let Some(lockout) = plan.lockout_to_confirm()
        && !options.allow_lockout
    {
        return Err(ApplyError::Lockout(lockout.clone()));
    }
    run(daemon, store, &plan, false).await
}

/// Steps 2 to 4. `discard`: a failure that changed nothing deletes the journal.
async fn run<D: Daemon>(
    daemon: &D,
    store: &Store,
    plan: &Plan,
    discard: bool,
) -> std::result::Result<Outcome, ApplyError> {
    let mut outcome = Outcome::default();
    match write_all(daemon, plan, &mut outcome).await {
        Ok(()) => {
            store.remove().map_err(ApplyError::Journal)?;
            Ok(outcome)
        }
        Err(failed) => {
            // why: these two mean the daemon did not take the write; any other failure may have
            // happened on the daemon's side before the answer was lost
            let refused = matches!(failed.cause, Error::NotAuthorized | Error::Refused(_));
            let left = if discard && refused && !outcome.changed() {
                store.remove().map_err(ApplyError::Journal)?;
                Left::Unchanged
            } else {
                Left::Interrupted
            };
            Err(ApplyError::of_write(failed, left, outcome.prompts))
        }
    }
}

/// The writes of `plan`, in order. A failed append names its rule.
async fn write_all<D: Daemon>(
    daemon: &D,
    plan: &Plan,
    outcome: &mut Outcome,
) -> std::result::Result<(), Failed> {
    for rule in &plan.append {
        outcome.prompts += 1;
        daemon
            .append_rule(rule, Position::Last, false)
            .await
            .map_err(|cause| Failed {
                cause,
                rule: Some(rule.clone()),
            })?;
        outcome.appended += 1;
    }
    for rule in &plan.remove {
        outcome.prompts += 1;
        daemon.remove_rule(rule.id).await?;
        outcome.removed += 1;
    }
    for change in &plan.devices {
        outcome.prompts += 1;
        match daemon
            .apply_device_policy(change.device, change.target, false)
            .await
        {
            Ok(_) => outcome.devices_updated += 1,
            // why: the only refusal for a temporary change is a device that is no longer there
            Err(Error::Refused(_)) => outcome.devices_gone.push(change.device),
            Err(other) => return Err(other.into()),
        }
    }
    Ok(())
}

/// The helper of ADR 0015 as the app reaches it: one call applies a whole change, behind one
/// password prompt.
pub trait Helper {
    /// Moves the live rules from `expected` to `target`, as [`check`], [`recheck`] and
    /// [`write()`] say, and returns what it did. `label` is the caller's word for the change, which the
    /// prompt does not show (ADR 0020).
    ///
    /// # Errors
    /// [`ApplyError::Daemon`] with [`Left::Unchanged`] when nothing was written (a refusal, a
    /// dismissed or refused prompt), [`Left::Interrupted`] when something may have been.
    fn apply_rules(
        &self,
        label: &str,
        expected: &[Rule],
        target: &[Rule],
        options: Options,
    ) -> impl std::future::Future<Output = std::result::Result<Outcome, ApplyError>>;

    /// As [`Helper::apply_rules`], to the saved preset `id` (ADR 0020): `target` is its enabled
    /// rules as the store holds them, and the prompt names it.
    ///
    /// # Errors
    /// As [`Helper::apply_rules`].
    fn apply_preset(
        &self,
        id: &str,
        expected: &[Rule],
        target: &[Rule],
        options: Options,
    ) -> impl std::future::Future<Output = std::result::Result<Outcome, ApplyError>>;
}

/// What a change through the helper is: rules under the caller's label (`ApplyRules`), or a saved
/// preset (`ApplyPreset`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Via<'a> {
    Rules(&'a str),
    Preset(&'a str),
}

/// [`apply`] through the helper: the same checks and journal, then one call and one prompt. A
/// prompt that is dismissed or refused is reported as [`Error::NotAuthorized`] and the journal is
/// deleted; nothing is then written another way.
///
/// # Errors
/// As [`apply`].
pub async fn apply_through<D: Daemon, H: Helper>(
    daemon: &D,
    helper: &H,
    store: &Store,
    label: &str,
    target: &[Rule],
    options: Options,
) -> std::result::Result<Outcome, ApplyError> {
    apply_via(daemon, helper, store, Via::Rules(label), target, options).await
}

/// [`apply_through`] as `via` says: under a label, or to a saved preset whose enabled rules are
/// `target`. With nothing to write the Helper is not called; the caller names the preset.
///
/// # Errors
/// As [`apply`].
pub async fn apply_via<D: Daemon, H: Helper>(
    daemon: &D,
    helper: &H,
    store: &Store,
    via: Via<'_>,
    target: &[Rule],
    options: Options,
) -> std::result::Result<Outcome, ApplyError> {
    if store.read().map_err(ApplyError::Journal)?.is_some() {
        return Err(ApplyError::Pending);
    }
    let (journal, plan) = journal_and_plan(daemon, target, options)
        .await
        .map_err(unchanged)?;
    if let Some(lockout) = plan.lockout_to_confirm()
        && !options.allow_lockout
    {
        return Err(ApplyError::Lockout(lockout.clone()));
    }
    if plan.is_empty() {
        return Ok(Outcome::default());
    }
    store.write(&journal).map_err(ApplyError::Journal)?;
    let result = match via {
        Via::Rules(label) => {
            helper
                .apply_rules(label, &journal.old, &journal.target, options)
                .await
        }
        Via::Preset(id) => {
            helper
                .apply_preset(id, &journal.old, &journal.target, options)
                .await
        }
    };
    settle_journal(store, result, true)
}

/// [`resolve`] through the helper: one call, with the live rules as the ones expected and the
/// journal's old set or target as the target. Finishing an apply of the saved preset `preset`
/// goes as `ApplyPreset`, whose prompt names the preset and which makes it the active one
/// (ADR 0025); anything else goes as `ApplyRules`, with `label`, which its prompt does not show
/// (ADR 0020). When there is
/// nothing to write the helper is not called, so a preset is not made active.
///
/// # Errors
/// As [`resolve`].
pub async fn resolve_through<D: Daemon, H: Helper>(
    daemon: &D,
    helper: &H,
    store: &Store,
    journal: &Journal,
    resolution: Resolution,
    (label, preset): (&str, Option<&str>),
    options: Options,
) -> std::result::Result<Outcome, ApplyError> {
    let interrupted = |cause| ApplyError::Daemon {
        cause,
        left: Left::Interrupted,
        prompts: 0,
    };
    let snapshot = snapshot(daemon).await.map_err(interrupted)?;
    let plan = compute(&snapshot, journal, resolution, options);
    if let Some(lockout) = plan.lockout_to_confirm()
        && !options.allow_lockout
    {
        return Err(ApplyError::Lockout(lockout.clone()));
    }
    if plan.is_empty() {
        store.remove().map_err(ApplyError::Journal)?;
        return Ok(Outcome::default());
    }
    let live: Vec<Rule> = snapshot.live.into_iter().map(|r| r.rule).collect();
    let result = match (resolution, preset) {
        (Resolution::FinishTarget, Some(id)) => {
            helper
                .apply_preset(id, &live, &journal.target, options)
                .await
        }
        (Resolution::FinishTarget, None) => {
            helper
                .apply_rules(label, &live, &journal.target, options)
                .await
        }
        (Resolution::RestoreOld, _) => {
            helper
                .apply_rules(label, &live, &journal.old, options)
                .await
        }
    };
    settle_journal(store, result, false)
}

/// Deletes the journal after the helper's answer when the change is done, or when nothing was
/// written and `discard`; otherwise keeps it and says so.
fn settle_journal(
    store: &Store,
    result: std::result::Result<Outcome, ApplyError>,
    discard: bool,
) -> std::result::Result<Outcome, ApplyError> {
    match result {
        Ok(outcome) => {
            store.remove().map_err(ApplyError::Journal)?;
            Ok(outcome)
        }
        Err(
            error @ (ApplyError::Lockout(_)
            | ApplyError::Daemon {
                left: Left::Unchanged,
                ..
            }
            | ApplyError::Rejected {
                left: Left::Unchanged,
                ..
            }),
        ) if discard => {
            store.remove().map_err(ApplyError::Journal)?;
            Err(error)
        }
        Err(ApplyError::Daemon { cause, prompts, .. }) => Err(ApplyError::Daemon {
            cause,
            left: Left::Interrupted,
            prompts,
        }),
        Err(ApplyError::Rejected {
            rule,
            reason,
            prompts,
            ..
        }) => Err(ApplyError::Rejected {
            rule,
            reason,
            left: Left::Interrupted,
            prompts,
        }),
        Err(other) => Err(other),
    }
}
