//! The daemon seam: what the app asks of `usbguard-daemon`, and the two things that answer.
//!
//! [`Daemon`] is the trait the rest of the app talks to. [`DBusDaemon`] implements it over the
//! system bus (the three `org.usbguard1` interfaces of ADR 0004) and [`FakeDaemon`] implements it
//! in memory, with the daemon's own semantics, for tests and for running the UI without a daemon.
//!
//! # Runtime
//!
//! Nothing here needs a particular async runtime. The D-Bus client is `zbus` with its default
//! runtime (it drives its own socket I/O), so every future in this module is plain
//! `std::future` and runs under any executor, or under `futures::executor::block_on` as the tests
//! do. The event stream is a `futures_util::Stream`; nothing is spawned. The UI bridge is free to
//! use Qt's event loop, a thread or tokio to poll it.
//!
//! # Semantics worth knowing (checked against `USBGuard` 1.1.4)
//!
//! - [`Daemon::append_rule`] does not re-evaluate the devices that are already connected: the new
//!   rule applies to the next device that appears. Apply a device's policy explicitly.
//! - [`Daemon::apply_device_policy`] with `permanent` *upserts*: it rewrites the one rule that
//!   matches the device (ignoring its port and parent), or appends a rule when none does, and fails
//!   when several do. A permanent `allow` carries `parent-hash` (and `via-port` only when the daemon
//!   runs with `DeviceRulesWithPort=true`); a `block` or `reject` carries neither.
//! - [`Daemon::remove_rule`] and a permanent [`Daemon::append_rule`] write the rule file; a
//!   temporary one lives until the daemon restarts.
//! - [`Daemon::set_parameter`] returns the previous value.
//! - The policy interface has no signals: rule changes made by someone else are only seen by
//!   listing again.
//! - [`DeviceHandle`]s and [`RuleId`]s belong to one run of the daemon. On [`Event::DaemonStarted`]
//!   and [`Event::DaemonStopped`] drop every one you hold and list again.
//! - [`DeviceTarget`] has no `match`/`device`; a listing query is a [`Rule`] whose target is `match`,
//!   `device`, `allow` or `block` (`reject` is refused by the daemon).

mod dbus;
mod fake;
mod proxy;
#[cfg(test)]
mod tests;

use std::fmt;
use std::future::Future;
use std::pin::Pin;

use futures_util::Stream;

#[cfg(test)]
pub(crate) use dbus::call_on;
pub(crate) use dbus::from_zbus;
pub use dbus::{Availability, DBusDaemon, SystemBus};
pub(crate) use dbus::{bus, unreadable_rule, wire};
pub use fake::{Call, Failure, FakeDaemon, PluggedDevice};

use crate::rule::{Attribute, Condition, ConditionName, Multi, ParseError, Rule, Target};

/// The daemon's number for a connected device. Valid until the daemon restarts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DeviceHandle(pub u32);

/// The daemon's number for a rule in its policy. Rules change places and ids when the policy is
/// reloaded, so keep one only as long as the policy you listed it from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RuleId(pub u32);

impl fmt::Display for DeviceHandle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl fmt::Display for RuleId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// What a device can be authorized as. The daemon's numeric form (0, 1, 2) is [`Self::code`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DeviceTarget {
    Allow,
    Block,
    Reject,
}

impl DeviceTarget {
    /// The number the D-Bus interface uses.
    #[must_use]
    pub const fn code(self) -> u32 {
        match self {
            Self::Allow => 0,
            Self::Block => 1,
            Self::Reject => 2,
        }
    }

    #[must_use]
    pub const fn from_code(code: u32) -> Option<Self> {
        match code {
            0 => Some(Self::Allow),
            1 => Some(Self::Block),
            2 => Some(Self::Reject),
            _ => None,
        }
    }

    /// The same decision as a rule target.
    #[must_use]
    pub const fn target(self) -> Target {
        match self {
            Self::Allow => Target::Allow,
            Self::Block => Target::Block,
            Self::Reject => Target::Reject,
        }
    }

    #[must_use]
    pub const fn from_target(target: Target) -> Option<Self> {
        match target {
            Target::Allow => Some(Self::Allow),
            Target::Block => Some(Self::Block),
            Target::Reject => Some(Self::Reject),
            Target::Match | Target::Device => None,
        }
    }
}

/// A connected device: the daemon's handle, its authorization state and its device rule (the rule
/// whose target is that state and whose attributes describe the device).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    pub handle: DeviceHandle,
    pub target: DeviceTarget,
    pub rule: Rule,
    /// The daemon's text for the device when this client cannot read it as a rule (#128). The
    /// device is still connected, and can be allowed or blocked by its handle, but nothing is known
    /// about it: see [`Device::unread`] for what `rule` holds then, and [`readable`] for the
    /// callers that have to know every device.
    pub unreadable: Option<String>,
}

impl Device {
    /// A device the daemon lists with a description this client cannot read. Its rule is the
    /// target with `if false`: it describes nothing, and a rule made from it by mistake matches no
    /// device (a bare `allow` would match every one).
    #[must_use]
    pub fn unread(handle: DeviceHandle, target: DeviceTarget, text: &str) -> Self {
        let mut rule = Rule::new(target.target());
        if let Ok(never) = Condition::new(false, ConditionName::False, None) {
            // why: a new rule has no attribute yet, so none is defined twice
            let _ = rule.push_attribute(Attribute::If(Multi::one(never)));
        }
        Self {
            handle,
            target,
            rule,
            unreadable: Some(text.to_owned()),
        }
    }

    /// The error for a caller that has to understand this device, when it cannot be read.
    #[must_use]
    pub fn unread_error(&self) -> Option<Error> {
        self.unreadable.as_ref().map(|text| {
            Error::Unreadable(Box::new(Unreadable {
                text: text.clone(),
                why: "it is not a device description this app knows".to_owned(),
            }))
        })
    }
}

/// `devices`, for a caller that decides something from every device's description (a rule
/// change, a generated policy, the helper).
///
/// # Errors
/// [`Error::Unreadable`], naming the first device this client cannot read.
pub fn readable(devices: Vec<Device>) -> Result<Vec<Device>> {
    match devices.iter().find_map(Device::unread_error) {
        Some(error) => Err(error),
        None => Ok(devices),
    }
}

/// A rule of the policy with the daemon's id for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PolicyRule {
    pub id: RuleId,
    pub rule: Rule,
}

/// A rule as the daemon listed it: its id, its text as the daemon sent it and the model of it, or
/// why the model could not read it. A rule this client cannot parse is still a rule of the policy
/// that the user can see and delete.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuleLine {
    pub id: RuleId,
    pub text: String,
    pub rule: std::result::Result<Rule, ParseError>,
}

/// Where [`Daemon::append_rule`] puts a rule. (The interface also has a "first" position, parent
/// id 0, but the daemon's policy refuses it, so it is not offered.)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Position {
    /// At the end, after every rule.
    Last,
    /// Right after the rule with this id.
    After(RuleId),
}

/// What the daemon does with a device that appears, `InsertedDevicePolicy`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum InsertedDevicePolicy {
    Block,
    Reject,
    Keep,
    ApplyPolicy,
}

impl InsertedDevicePolicy {
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::Block => "block",
            Self::Reject => "reject",
            Self::Keep => "keep",
            Self::ApplyPolicy => "apply-policy",
        }
    }

    #[must_use]
    pub fn from_keyword(word: &str) -> Option<Self> {
        [Self::Block, Self::Reject, Self::Keep, Self::ApplyPolicy]
            .into_iter()
            .find(|p| p.keyword() == word)
    }
}

/// The two parameters the daemon exposes over D-Bus.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ParameterName {
    InsertedDevicePolicy,
    ImplicitPolicyTarget,
}

impl ParameterName {
    /// The name on the wire.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::InsertedDevicePolicy => "InsertedDevicePolicy",
            Self::ImplicitPolicyTarget => "ImplicitPolicyTarget",
        }
    }

    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        [Self::InsertedDevicePolicy, Self::ImplicitPolicyTarget]
            .into_iter()
            .find(|p| p.name() == name)
    }
}

/// A parameter and its value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Parameter {
    InsertedDevicePolicy(InsertedDevicePolicy),
    /// What happens to a device no rule matches.
    ImplicitPolicyTarget(DeviceTarget),
}

impl Parameter {
    #[must_use]
    pub const fn name(self) -> ParameterName {
        match self {
            Self::InsertedDevicePolicy(_) => ParameterName::InsertedDevicePolicy,
            Self::ImplicitPolicyTarget(_) => ParameterName::ImplicitPolicyTarget,
        }
    }

    /// The value on the wire.
    #[must_use]
    pub const fn value(self) -> &'static str {
        match self {
            Self::InsertedDevicePolicy(policy) => policy.keyword(),
            Self::ImplicitPolicyTarget(target) => target.target().keyword(),
        }
    }

    /// Reads a value the daemon sent; `None` when it is not one this client knows.
    #[must_use]
    pub fn parse(name: ParameterName, value: &str) -> Option<Self> {
        match name {
            ParameterName::InsertedDevicePolicy => {
                InsertedDevicePolicy::from_keyword(value).map(Self::InsertedDevicePolicy)
            }
            ParameterName::ImplicitPolicyTarget => Target::from_keyword(value)
                .and_then(DeviceTarget::from_target)
                .map(Self::ImplicitPolicyTarget),
        }
    }
}

/// What a signal says about a device's presence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Presence {
    /// Already there when the daemon started (the daemon sends it before any client can listen).
    Present,
    Insert,
    Update,
    Remove,
}

impl Presence {
    #[must_use]
    pub const fn from_code(code: u32) -> Option<Self> {
        match code {
            0 => Some(Self::Present),
            1 => Some(Self::Insert),
            2 => Some(Self::Update),
            3 => Some(Self::Remove),
            _ => None,
        }
    }
}

/// The rule that decided a device's authorization.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatchedRule {
    Rule(RuleId),
    /// No rule matched: `ImplicitPolicyTarget` or `InsertedDevicePolicy` decided.
    Implicit,
    /// No rule was involved, as with a temporary `apply_device_policy`.
    None,
}

impl MatchedRule {
    const IMPLICIT: u32 = u32::MAX - 1;
    const NONE: u32 = u32::MAX;

    #[must_use]
    pub const fn from_wire(id: u32) -> Self {
        match id {
            Self::IMPLICIT => Self::Implicit,
            Self::NONE => Self::None,
            id => Self::Rule(RuleId(id)),
        }
    }
}

/// Something the daemon or the bus announced.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    DevicePresenceChanged {
        device: DeviceHandle,
        presence: Presence,
        target: DeviceTarget,
        rule: Rule,
        /// The daemon's text when `rule` could not be read from it, as [`Device::unreadable`].
        unreadable: Option<String>,
    },
    /// Sent when the target changed, or when no rule matched.
    DevicePolicyChanged {
        device: DeviceHandle,
        old: DeviceTarget,
        new: DeviceTarget,
        rule: Rule,
        matched: MatchedRule,
    },
    /// Sent whenever a policy was applied to a device, changed or not.
    DevicePolicyApplied {
        device: DeviceHandle,
        target: DeviceTarget,
        rule: Rule,
        matched: MatchedRule,
    },
    ParameterChanged {
        name: String,
        old: String,
        new: String,
    },
    /// The daemon hit an error it could not report to a caller.
    ExceptionMessage {
        context: String,
        object: String,
        reason: String,
    },
    /// `org.usbguard1` has an owner again (the daemon started or restarted). Drop every
    /// [`DeviceHandle`] and [`RuleId`] and list again.
    DaemonStarted,
    /// `org.usbguard1` lost its owner. Calls fail with [`Error::NotRunning`] until
    /// [`Event::DaemonStarted`].
    DaemonStopped,
    /// A signal arrived that this client could not read; kept so nothing vanishes silently.
    Unreadable { signal: String, reason: String },
}

/// A stream of [`Event`]s. It ends when the connection closes.
pub type Events = Pin<Box<dyn Stream<Item = Event> + Send>>;

/// What a client that has to understand everything cannot read, for [`Error::Unreadable`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unreadable {
    /// The rule or the device description as the daemon wrote it: data, shown as it is.
    pub text: String,
    /// What the parser says of it: English, for the log only (see [`fmt::Display` for `Error`]), never shown.
    pub why: String,
}

/// Why a call failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// polkit refused the call: the user denied it, dismissed the prompt, or the session may not
    /// do it at all. The daemon reports all of these alike, so they cannot be told apart.
    NotAuthorized,
    /// `org.usbguard1` has no owner (or lost it during the call).
    NotRunning,
    /// `usbguard-dbus` owns the name but is not connected to the daemon behind it: for its first
    /// second after it starts, and for as long as the daemon is away under it. The call may work a
    /// moment later, and the bus says nothing when it does.
    NotReady,
    /// The service answers, but not as `USBGuard` 1.1.2 or newer does (a missing interface or
    /// method, a reply of an unexpected shape).
    Incompatible(String),
    /// The daemon understood the call and refused it, for example an unknown device or rule id, or a
    /// rule it cannot use.
    Refused(String),
    /// The daemon listed a rule or a device this client cannot read, to a caller that has to
    /// understand every one. `text` is the rule or the device description as the daemon wrote it, `why` what the
    /// parser says of it.
    Unreadable(Box<Unreadable>),
    /// A job of the app that was to call the daemon stopped before it answered. Its text (see [`fmt::Display`]) is
    /// for the log, never shown: the user reads the catalog's words ([`crate::text::Message::explain`]).
    Stopped,
    /// Anything else: no system bus, a closed connection, an authorization service that failed.
    Other(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotAuthorized => f.write_str("not authorized"),
            Self::NotRunning => f.write_str("the USBGuard daemon is not running"),
            Self::NotReady => {
                f.write_str("the USBGuard D-Bus service is not connected to the daemon")
            }
            Self::Incompatible(why) => write!(f, "incompatible USBGuard service: {why}"),
            Self::Refused(why) => write!(f, "the daemon refused: {why}"),
            Self::Unreadable(unreadable) => write!(
                f,
                "this app cannot read `{}`: {}",
                unreadable.text, unreadable.why
            ),
            Self::Stopped => f.write_str("the job stopped unexpectedly"),
            Self::Other(why) => f.write_str(why),
        }
    }
}

impl Error {
    /// The text for the log: English, never shown. It leaves out the rule or the device description of
    /// [`Error::Unreadable`], which can hold a serial number.
    #[must_use]
    pub fn for_log(&self) -> String {
        match self {
            Self::Unreadable(unreadable) => {
                format!(
                    "this app cannot read a rule or a device: {}",
                    unreadable.why
                )
            }
            other => other.to_string(),
        }
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

/// Everything the app does with `usbguard-daemon`.
///
/// Calls that change something are the writes of ADR 0004: over D-Bus each one is its own polkit
/// prompt and may fail with [`Error::NotAuthorized`]. The reads are `list_*` and `get_parameter`.
pub trait Daemon {
    /// The connected devices matching `query`, in no particular order. `query` is a rule: its
    /// target says which devices (`match` or `device`: all; `allow` or `block`: those in that
    /// state) and its attributes narrow them (`match with-interface one-of { 03:00:01 }`).
    ///
    /// A device whose description cannot be read as a rule is listed all the same
    /// ([`Device::unreadable`]): one odd device must not hide the others. Pass the list through
    /// [`readable`] where every device has to be understood.
    ///
    /// # Errors
    /// [`Error::Refused`] for a `reject` query; the usual call errors.
    fn list_devices(&self, query: &Rule) -> impl Future<Output = Result<Vec<Device>>> + Send;

    /// Authorizes `device` as `target`. With `permanent`, also upserts a rule so the decision
    /// survives (see the module documentation) and returns its id; otherwise `None`.
    ///
    /// # Errors
    /// [`Error::Refused`] for an unknown device, or a permanent change that matches several rules.
    fn apply_device_policy(
        &self,
        device: DeviceHandle,
        target: DeviceTarget,
        permanent: bool,
    ) -> impl Future<Output = Result<Option<RuleId>>> + Send;

    /// The rules in evaluation order, all of them or only those with `label`.
    ///
    /// # Errors
    /// [`Error::Unreadable`], naming the rule, when the policy holds one this client cannot
    /// parse: this is for the callers that have to understand every rule. The usual call errors.
    fn list_rules(
        &self,
        label: Option<&str>,
    ) -> impl Future<Output = Result<Vec<PolicyRule>>> + Send;

    /// [`Self::list_rules`], but a rule that cannot be parsed is kept as text instead of failing the
    /// listing.
    ///
    /// # Errors
    /// The usual call errors.
    fn list_rule_lines(
        &self,
        label: Option<&str>,
    ) -> impl Future<Output = Result<Vec<RuleLine>>> + Send;

    /// Adds `rule` at `position` and returns its id. `temporary` keeps it out of the rule file.
    ///
    /// # Errors
    /// [`Error::Refused`] for an unknown parent rule.
    fn append_rule(
        &self,
        rule: &Rule,
        position: Position,
        temporary: bool,
    ) -> impl Future<Output = Result<RuleId>> + Send;

    /// Removes a rule.
    ///
    /// # Errors
    /// [`Error::Refused`] for an unknown id.
    fn remove_rule(&self, id: RuleId) -> impl Future<Output = Result<()>> + Send;

    /// # Errors
    /// [`Error::Incompatible`] when the daemon sends a value this client does not know.
    fn get_parameter(&self, name: ParameterName) -> impl Future<Output = Result<Parameter>> + Send;

    /// Sets a parameter and returns the value it had.
    ///
    /// # Errors
    /// [`Error::Refused`] when the daemon rejects the value.
    fn set_parameter(&self, value: Parameter) -> impl Future<Output = Result<Parameter>> + Send;

    /// Subscribes to the daemon's signals and to the daemon starting and stopping.
    ///
    /// # Errors
    /// The usual call errors.
    fn events(&self) -> impl Future<Output = Result<Events>> + Send;
}
