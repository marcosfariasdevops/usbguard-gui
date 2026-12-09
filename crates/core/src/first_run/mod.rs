//! First run (issue #10): what to do when `USBGuard` is missing, stopped, unreadable or has no policy.
//!
//! The connection loop ([`crate::connection`]) tells the states apart from the bus alone; this
//! module is what the pages for them need:
//!
//! - [`commands`]: the commands the user copies. The app never runs them. [`Explained::content`] is the page
//!   of each state that has one, with the commands and lines it shows.
//! - an empty policy, with the daemon running: [`load`] lists the connected devices as
//!   [`Candidate`]s, [`review`] shows the rules a choice would write and what it costs, and
//!   [`generate`] writes them with [`crate::apply`] (D-Bus, never `rules.conf`), which then allows
//!   the chosen devices that are connected now. With the helper installed (ADR 0015) the whole
//!   change is one password prompt; without it, one per write.
//! - a journal left by an interrupted change: [`interrupted`] says what is live and what each way
//!   out costs, [`settle`] takes one.
//!
//! # What is checked by default
//!
//! Nothing is trusted silently: a device with no rule stays blocked. A device is **called out**, and
//! unchecked by default, when it is
//!
//! - **external**: its `with-connect-type` is anything but `hardwired`. The kernel reads that from
//!   the firmware: `hotplug` is a port the user can plug into (also what a dock or a hub offers),
//!   `hardwired` is a device soldered inside (a laptop's camera or fingerprint reader), and
//!   `unknown`, `not used` or no attribute at all are treated as external, since the app cannot
//!   tell; or
//! - **storage**: it has a mass-storage interface (class `08`), whichever port it is in.
//!
//! The one exception is a **root hub** (a hub with no parent, class `09`): it is the computer's
//! own USB controller, every device behind it needs it allowed, and it is always checked.
//!
//! An external keyboard or mouse is called out too, so a desktop with only a USB keyboard starts with
//! nothing checked. That would leave no working input device after the next boot, so the
//! lock-out guard stops the change until a keyboard or mouse is checked ([`Review::lockout`]).

pub mod commands;
mod explained;
mod selection;
pub use explained::{Content, Emblem, Explained, Piece};
pub use selection::Selection;
#[cfg(test)]
mod tests;

use crate::apply::{self, ApplyError, Journal, Left, Live, Resolution, Store};
use crate::connection::Connector;
use crate::daemon::{
    Availability, Daemon, Device, DeviceHandle, DeviceTarget, Error, Parameter, ParameterName,
};
use crate::devices::text::sanitize;
use crate::devices::{Kind, Row, UsbIds};
use crate::guard::{self, Fate, Lockout};
use crate::policy::{Options as PolicyOptions, generate_from};
use crate::rule::{Attribute, Rule, Target};
use crate::text::pages::{self, guide};
use crate::text::{Fault, Message};

/// The longest a rule is shown, in characters.
const RULE_LIMIT: usize = 512;

/// A connected device the user can choose to allow, with how it is called out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub row: Row,
    /// In a port the user can plug into, or of a kind the app cannot tell.
    pub external: bool,
    /// Has a mass-storage interface.
    pub storage: bool,
    /// A root hub: always allowed, not a choice.
    pub required: bool,
    /// The rule that would allow it, as it is shown.
    pub rule: String,
}

/// What is said about a device to choose from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallOut {
    /// A root hub: always allowed.
    Always,
    ExternalStorage,
    Storage,
    External,
}

impl CallOut {
    /// Whether it is a warning, and not a note.
    #[must_use]
    pub const fn warns(self) -> bool {
        !matches!(self, Self::Always)
    }
}

impl Candidate {
    /// Who made it and what it is ([`Row::maker`]); empty when the USB ID database does not say.
    #[must_use]
    pub fn maker(&self) -> String {
        self.row.maker()
    }

    /// What is said about it in the list, if anything.
    #[must_use]
    pub const fn call_out(&self) -> Option<CallOut> {
        match (self.required, self.external, self.storage) {
            (true, ..) => Some(CallOut::Always),
            (false, true, true) => Some(CallOut::ExternalStorage),
            (false, false, true) => Some(CallOut::Storage),
            (false, true, false) => Some(CallOut::External),
            (false, false, false) => None,
        }
    }

    /// External or storage: shown with a warning and unchecked.
    #[must_use]
    pub const fn called_out(&self) -> bool {
        self.external || self.storage
    }

    #[must_use]
    pub const fn checked_by_default(&self) -> bool {
        self.required || !self.called_out()
    }
}

fn connect_type(device: &Device) -> Option<&str> {
    device.rule.attributes().iter().find_map(|a| match a {
        Attribute::WithConnectType(m) => m.values().first().map(String::as_str),
        _ => None,
    })
}

/// The devices as choices: the ones that are checked by default first, then the called-out ones,
/// each group in the order of their handles.
#[must_use]
pub fn candidates(devices: &[Device], ids: &UsbIds) -> Vec<Candidate> {
    let hashes = guard::hashes_of(devices);
    let mut out: Vec<Candidate> = devices
        .iter()
        .map(|device| {
            let row = Row::new(device, ids);
            let required = guard::is_root_hub(device, &hashes);
            let rule = crate::policy::rule_for(device, PolicyOptions::default()).0;
            Candidate {
                external: !required && connect_type(device) != Some("hardwired"),
                storage: row.kinds.contains(&Kind::Storage),
                required,
                rule: sanitize(&rule.to_string(), RULE_LIMIT),
                row,
            }
        })
        .collect();
    out.sort_by_key(|c| (c.called_out(), c.row.handle));
    out
}

/// The rules for the devices in `checked` and every root hub, in handle order, equal rules once.
/// A device that is not checked has no rule.
#[must_use]
pub fn rules_for(devices: &[Device], checked: &[DeviceHandle]) -> Vec<Rule> {
    let hashes = guard::hashes_of(devices);
    let mut chosen: Vec<Device> = devices
        .iter()
        .filter(|d| checked.contains(&d.handle) || guard::is_root_hub(d, &hashes))
        .cloned()
        .collect();
    chosen.sort_by_key(|d| d.handle);
    generate_from(&chosen, PolicyOptions::default())
        .into_iter()
        .map(|g| g.rule)
        .collect()
}

/// Why a first-run step did not happen, or not entirely.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The daemon has rules: generating would replace them. Nothing was written.
    NotEmpty,
    /// There is no rule to write: nothing is chosen and no root hub is connected. Nothing was written.
    NothingChosen,
    /// The rules would leave no working input device (the names are the ones that would stop).
    /// Nothing was written.
    Lockout(Vec<String>),
    /// An earlier change left a journal: settle it first. Nothing was written.
    Pending,
    /// The journal could not be read, written or deleted.
    Journal(String),
    /// A call failed. `unfinished`: some writes went through and the journal is kept, so the next
    /// start offers to restore or finish.
    Daemon { error: Error, unfinished: bool },
    /// The daemon refused to take `rule` (canonical form), for `reason`. `unfinished` as above.
    Rejected {
        rule: String,
        reason: String,
        unfinished: bool,
    },
}

impl Failure {
    /// A stable name for the logs, which the KDE frontend's keys for its QML agree with: no UI
    /// text. A frontend decides by the session's `Problem`, not by this.
    #[must_use]
    pub const fn key(&self) -> &'static str {
        match self {
            Self::NotEmpty => "notEmpty",
            Self::NothingChosen => "nothingChosen",
            Self::Lockout(_) => "lockout",
            Self::Pending => "pending",
            Self::Journal(_) => "journal",
            Self::Daemon {
                error: Error::NotAuthorized,
                ..
            } => "denied",
            Self::Daemon {
                error: Error::NotRunning | Error::NotReady,
                ..
            } => "notRunning",
            Self::Daemon { .. } => "error",
            Self::Rejected { .. } => "rejected",
        }
    }

    /// The system's own words, for the failures that have any.
    #[must_use]
    pub fn detail(&self) -> String {
        match self {
            Self::Journal(_) => Message::explain_fault(Fault::JournalUnusable),
            Self::Daemon { error, .. } => Message::explain(error),
            Self::Rejected { .. } => Message::explain_fault(Fault::Refused),
            _ => String::new(),
        }
    }

    /// The system's own text, English, for the log: never shown (see [`Failure::detail`]). Empty for the failures that
    /// have none.
    #[must_use]
    pub fn raw(&self) -> String {
        match self {
            Self::Journal(why) => why.clone(),
            Self::Daemon { error, .. } => error.for_log(),
            // not the rule: it can hold a serial number
            Self::Rejected { reason, .. } => format!("the daemon refused a rule: {reason}"),
            _ => String::new(),
        }
    }

    #[must_use]
    pub const fn unfinished(&self) -> bool {
        matches!(
            self,
            Self::Daemon {
                unfinished: true,
                ..
            } | Self::Rejected {
                unfinished: true,
                ..
            }
        )
    }

    /// The rule the daemon refused, for [`Failure::Rejected`]; else empty.
    #[must_use]
    pub fn rejected_rule(&self) -> &str {
        match self {
            Self::Rejected { rule, .. } => rule,
            _ => "",
        }
    }

    pub(crate) fn from_apply(error: ApplyError, devices: &[Device], ids: &UsbIds) -> Self {
        match error {
            ApplyError::Lockout(lockout) => Self::Lockout(names(&lockout, devices, ids)),
            ApplyError::Pending => Self::Pending,
            ApplyError::Journal(why) => Self::Journal(why),
            ApplyError::Daemon { cause, left, .. } => Self::Daemon {
                error: cause,
                unfinished: left == Left::Interrupted,
            },
            ApplyError::Rejected {
                rule, reason, left, ..
            } => Self::Rejected {
                rule: rule.to_string(),
                reason,
                unfinished: left == Left::Interrupted,
            },
        }
    }
}

impl From<Error> for Failure {
    fn from(error: Error) -> Self {
        Self::Daemon {
            error,
            unfinished: false,
        }
    }
}

fn names(lockout: &Lockout, devices: &[Device], ids: &UsbIds) -> Vec<String> {
    let handles: Vec<DeviceHandle> = lockout.devices.iter().map(|at| at.device).collect();
    names_of(&handles, devices, ids)
}

fn names_of(handles: &[DeviceHandle], devices: &[Device], ids: &UsbIds) -> Vec<String> {
    handles
        .iter()
        .filter_map(|at| devices.iter().find(|d| d.handle == *at))
        .map(|d| {
            let row = Row::new(d, ids);
            if row.label().is_empty() {
                row.port
            } else {
                row.label().to_owned()
            }
        })
        .collect()
}

const fn options(other_inputs: usize, allow_lockout: bool, helper: bool) -> apply::Options {
    apply::Options {
        other_inputs,
        allow_lockout,
        through_helper: helper,
    }
}

/// Connects to the daemon, but only when the bus says it runs: asking an activatable service that
/// is stopped would start it, with whatever policy it has (ADR 0004).
///
/// # Errors
/// [`Error::NotRunning`] when it does not run, whatever the reason; what the bus fails with.
pub async fn open<C: Connector>(bus: &C) -> Result<C::Daemon, Failure> {
    match bus.availability().await? {
        Availability::Running => Ok(bus.connect().await?),
        Availability::Stopped | Availability::NotInstalled => Err(Error::NotRunning.into()),
    }
}

/// The connected input devices, when `rules` leave none of them working after the next boot or
/// re-plug. Unlike [`guard::after_rules`] it counts the devices that are blocked now too: the daemon
/// blocks every device while the policy is empty, and the point of the generated policy is that
/// something works once it is applied. Like it, it counts a device behind a hub the rules do not
/// allow as not working ([`guard::fates`]).
fn input_lockout(
    devices: &[Device],
    rules: &[Rule],
    implicit: DeviceTarget,
    other_inputs: usize,
) -> Option<Vec<DeviceHandle>> {
    let inputs: Vec<(&Device, Fate)> = devices
        .iter()
        .zip(guard::fates(devices, rules, implicit))
        .filter(|(d, _)| guard::is_input(d))
        .collect();
    if inputs.is_empty() || other_inputs > 0 || inputs.iter().any(|(_, f)| *f == Fate::Stays) {
        return None;
    }
    Some(inputs.iter().map(|(d, _)| d.handle).collect())
}

async fn implicit_target<D: Daemon>(daemon: &D) -> Result<DeviceTarget, Failure> {
    match daemon
        .get_parameter(ParameterName::ImplicitPolicyTarget)
        .await?
    {
        Parameter::ImplicitPolicyTarget(target) => Ok(target),
        Parameter::InsertedDevicePolicy(_) => Err(Error::Incompatible(
            "ImplicitPolicyTarget came back as another parameter".to_owned(),
        )
        .into()),
    }
}

async fn devices_of<D: Daemon>(daemon: &D) -> Result<Vec<Device>, Failure> {
    let mut devices =
        crate::daemon::readable(daemon.list_devices(&Rule::new(Target::Match)).await?)?;
    devices.sort_by_key(|d| d.handle);
    Ok(devices)
}

/// The connected devices as choices, when the policy is empty.
///
/// # Errors
/// [`Failure::NotEmpty`] when the daemon has rules; what the reads fail with.
pub async fn load<D: Daemon>(daemon: &D, ids: &UsbIds) -> Result<Vec<Candidate>, Failure> {
    if !daemon.list_rules(None).await?.is_empty() {
        return Err(Failure::NotEmpty);
    }
    Ok(candidates(&devices_of(daemon).await?, ids))
}

/// The devices now and the rules for `checked`, when the policy is still empty.
async fn prepare<D: Daemon>(
    daemon: &D,
    checked: &[DeviceHandle],
) -> Result<(Vec<Device>, Vec<Rule>), Failure> {
    if !daemon.list_rules(None).await?.is_empty() {
        return Err(Failure::NotEmpty);
    }
    let devices = devices_of(daemon).await?;
    let rules = rules_for(&devices, checked);
    Ok((devices, rules))
}

/// What a choice would do, from reads only.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Review {
    /// The rules that would be written, as they are shown.
    pub rules: Vec<String>,
    /// How many password prompts writing them and allowing the devices costs (ADR 0004).
    pub prompts: usize,
    /// The input devices that would stop working after the next boot or re-plug, when that leaves
    /// none; the change is refused then.
    pub lockout: Option<Vec<String>>,
}

impl Review {
    /// Whether the choice can be written: it writes a rule, and leaves a keyboard or mouse working.
    #[must_use]
    pub fn writable(&self) -> bool {
        !self.rules.is_empty() && self.lockout.as_ref().is_none_or(Vec::is_empty)
    }
}

/// What of the first run runs, as far as its page goes by it; the session says it (`FirstRunEvent::Busy`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Work {
    /// Nothing runs.
    #[default]
    Idle,
    /// A job runs: the devices are listed, or an interrupted change is looked for or settled.
    Busy,
    /// The rules for the choice are written: from the confirmed Apply until its answer, while its password prompts
    /// are open.
    Writing,
}

impl Work {
    /// Whether a job of the first run runs, writing the rules too.
    #[must_use]
    pub const fn busy(self) -> bool {
        !matches!(self, Self::Idle)
    }
}

/// What the first run's page offers at a moment, from the latest review and what runs.
#[derive(Clone, Debug, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each bool is a separate answer the page shows on its own"
)]
pub struct Offer {
    /// Apply can be used: the latest choice was reviewed and can be written ([`Review::writable`]), and no
    /// job of the first run runs.
    pub apply: bool,
    /// Not now can be used: no job of the first run runs.
    pub skip: bool,
    /// The devices can be ticked and unticked: no job of the first run runs.
    pub choose: bool,
    /// The note that the password prompts wait shows: the rules are being written.
    pub waiting: bool,
    /// The warning that the choice would leave no keyboard or mouse working; `None` when it leaves one, and
    /// while the rules are being written, when the answer says what happened.
    pub lockout: Option<Message>,
}

impl Offer {
    /// The offer for the latest `review`, if there is one, while `work` runs.
    #[must_use]
    pub fn of(review: Option<&Review>, work: Work) -> Self {
        let busy = work.busy();
        let writing = work == Work::Writing;
        let names = review
            .and_then(|review| review.lockout.as_ref())
            .filter(|names| !names.is_empty() && !writing);
        Self {
            apply: !busy && review.is_some_and(Review::writable),
            skip: !busy,
            choose: !busy,
            waiting: writing,
            lockout: names.map(|names| Message::LockoutGenerate {
                names: names.clone(),
            }),
        }
    }

    /// Whether `candidate`'s box can be ticked or unticked: a device that is always allowed is not a choice.
    #[must_use]
    pub const fn may_tick(&self, candidate: &Candidate) -> bool {
        self.choose && !candidate.required
    }
}

/// The dry run of [`generate`]; `helper`: the helper is installed, so writing is one prompt.
///
/// # Errors
/// As [`load`].
pub async fn review<D: Daemon>(
    daemon: &D,
    ids: &UsbIds,
    other_inputs: usize,
    helper: bool,
    checked: &[DeviceHandle],
) -> Result<Review, Failure> {
    let (devices, target) = prepare(daemon, checked).await?;
    let plan = apply::plan(daemon, &target, options(other_inputs, false, helper)).await?;
    let lockout = input_lockout(
        &devices,
        &target,
        implicit_target(daemon).await?,
        other_inputs,
    );
    Ok(Review {
        rules: target
            .iter()
            .map(|r| sanitize(&r.to_string(), RULE_LIMIT))
            .collect(),
        prompts: plan.prompts(),
        lockout: lockout.map(|handles| names_of(&handles, &devices, ids)),
    })
}

/// Writes the rules for `checked` (and the root hubs), then allows those devices now: through the
/// `helper` in one password prompt (`label` goes with it and is not shown, ADR 0020), or without it over D-Bus, one prompt per
/// write. Only while the policy is empty, and never with a lock-out.
///
/// # Errors
/// [`Failure::NotEmpty`], [`Failure::NothingChosen`], [`Failure::Lockout`] (all before any write);
/// [`Failure::Pending`]; a failed call, whose [`Failure::unfinished`] says whether to settle the
/// journal.
pub async fn generate<D: Daemon, H: apply::Helper>(
    daemon: &D,
    store: &Store,
    ids: &UsbIds,
    other_inputs: usize,
    (helper, label): (Option<&H>, &str),
    checked: &[DeviceHandle],
) -> Result<apply::Outcome, Failure> {
    let (devices, target) = prepare(daemon, checked).await?;
    if target.is_empty() {
        return Err(Failure::NothingChosen);
    }
    if let Some(handles) = input_lockout(
        &devices,
        &target,
        implicit_target(daemon).await?,
        other_inputs,
    ) {
        return Err(Failure::Lockout(names_of(&handles, &devices, ids)));
    }
    let options = options(other_inputs, false, helper.is_some());
    match helper {
        Some(helper) => apply::apply_through(daemon, helper, store, label, &target, options).await,
        None => apply::apply(daemon, store, &target, options).await,
    }
    .map_err(|e| Failure::from_apply(e, &devices, ids))
}

/// What one way of settling a journal costs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub prompts: usize,
    /// The input devices that would stop working after the next boot or re-plug, when that leaves
    /// none: settling then needs the user's confirmation.
    pub lockout: Option<Vec<String>>,
}

/// A journal left behind, and what each way out does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Interrupted {
    /// How many rules the change started from and was going to.
    pub old: usize,
    pub target: usize,
    /// What is live now.
    pub live: Live,
    pub restore: Choice,
    pub finish: Choice,
}

impl Interrupted {
    /// What the page of the change says of it: what is live now, and each way out with its line and the warning
    /// it carries.
    #[must_use]
    pub fn explained(&self) -> Settling {
        let live = match self.live {
            Live::Old => guide::Fixed::StillOld,
            Live::Target => guide::Fixed::AtTarget,
            Live::Mixed => guide::Fixed::Mixed,
        };
        let way = |line: guide::Page, choice: &Choice| WayOut {
            line: Message::Page(pages::Page::Guide(line)),
            warning: Message::settle_warning(choice.lockout.as_deref()),
        };
        Settling {
            live: Message::Fixed(pages::Fixed::Guide(live)),
            restore: way(
                guide::Page::Restore {
                    rules: count(self.old),
                    prompts: count(self.restore.prompts),
                },
                &self.restore,
            ),
            finish: way(
                guide::Page::Finish {
                    rules: count(self.target),
                    prompts: count(self.finish.prompts),
                },
                &self.finish,
            ),
        }
    }
}

/// What the page of an interrupted change says of it ([`Interrupted::explained`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settling {
    /// Which rules are live now.
    pub live: Message,
    /// Restore the old rules.
    pub restore: WayOut,
    /// Finish the change.
    pub finish: WayOut,
}

/// One way out of an interrupted change, as its page says it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WayOut {
    /// How many rules it leaves and how many password prompts it takes.
    pub line: Message,
    /// That it would leave no keyboard or mouse after the next restart; `None` when it leaves one.
    pub warning: Option<Message>,
}

fn count(value: usize) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}

async fn choice<D: Daemon>(
    daemon: &D,
    journal: &Journal,
    resolution: Resolution,
    devices: &[Device],
    ids: &UsbIds,
    (other_inputs, helper): (usize, bool),
) -> Result<Choice, Failure> {
    let plan = apply::plan_resolution(
        daemon,
        journal,
        resolution,
        options(other_inputs, false, helper),
    )
    .await?;
    Ok(Choice {
        prompts: plan.prompts(),
        lockout: plan.lockout_to_confirm().map(|l| names(l, devices, ids)),
    })
}

/// The journal an interrupted change left, or `None`; `helper`: the helper is installed, so each
/// way out is one prompt.
///
/// # Errors
/// [`Failure::Journal`] for an unreadable journal; what the reads fail with.
pub async fn interrupted<D: Daemon>(
    daemon: &D,
    store: &Store,
    ids: &UsbIds,
    other_inputs: usize,
    helper: bool,
) -> Result<Option<Interrupted>, Failure> {
    let Some(pending) = apply::pending(daemon, store)
        .await
        .map_err(|e| Failure::from_apply(e, &[], ids))?
    else {
        return Ok(None);
    };
    let devices = devices_of(daemon).await?;
    let journal = &pending.journal;
    Ok(Some(Interrupted {
        old: journal.old.len(),
        target: journal.target.len(),
        live: pending.live,
        restore: choice(
            daemon,
            journal,
            Resolution::RestoreOld,
            &devices,
            ids,
            (other_inputs, helper),
        )
        .await?,
        finish: choice(
            daemon,
            journal,
            Resolution::FinishTarget,
            &devices,
            ids,
            (other_inputs, helper),
        )
        .await?,
    }))
}

/// Settles the journal the way the user chose, through the `helper` in one prompt, with `label`,
/// which is not shown (ADR 0020; or, finishing an apply of the saved preset `preset`, as that preset's apply), or without
/// it one prompt per write; `confirmed`: they saw the lock-out.
///
/// # Errors
/// [`Failure::Lockout`] (nothing written) unless `confirmed`; a failed call, which keeps the journal.
pub async fn settle<D: Daemon, H: apply::Helper>(
    daemon: &D,
    store: &Store,
    ids: &UsbIds,
    other_inputs: usize,
    (helper, label, preset): (Option<&H>, &str, Option<&str>),
    resolution: Resolution,
    confirmed: bool,
) -> Result<apply::Outcome, Failure> {
    let Some(journal) = store.read().map_err(Failure::Journal)? else {
        return Ok(apply::Outcome::default());
    };
    let devices = devices_of(daemon).await?;
    let options = options(other_inputs, confirmed, helper.is_some());
    match helper {
        Some(helper) => {
            apply::resolve_through(
                daemon,
                helper,
                store,
                &journal,
                resolution,
                (label, preset),
                options,
            )
            .await
        }
        None => apply::resolve(daemon, store, &journal, resolution, options).await,
    }
    .map_err(|e| Failure::from_apply(e, &devices, ids))
}
