//! Turning protection back on without a password prompt (ADR 0007).
//!
//! Every write to `usbguard-dbus` is `auth_admin` and polkit is told only the action, so a timer
//! ending Paused, or Locked switched on behind the screen lock, would sit on a prompt nobody
//! answers. The helper, `usbguard-gui-helper`, is a small service on the system bus that runs as
//! root and sets one of the daemon's two parameters for the caller, but only to a value that
//! [`protective`] accepts, or blocks a connected device that the policy would not let in now
//! ([`blockable`], ADR 0011), and only for a caller its own polkit action ([`ACTION`], yes for the
//! active session) allows. Loosening still goes to the daemon and its prompt.
//!
//! It also applies a whole rule change behind one password prompt (ADR 0015): [`apply_rules`]
//! runs the checks of [`crate::apply::check`] before it lets polkit prompt about
//! [`APPLY_ACTION`] (`auth_admin`, with the change's name and counts as details), then writes as
//! root.
//!
//! A caller polkit would never allow gets no answer about the daemon's state (ADR 0019): every
//! method asks polkit, without a prompt, before it reaches the daemon.
//!
//! [`protect`], [`block`] and [`apply_rules`] are the whole rule, over the [`Daemon`] and
//! [`Authority`] seams so the tests run it against the fake daemon; [`Service`] puts it on D-Bus;
//! [`installed`], [`set`], [`block_device`] and [`HelperClient`] are the app's side.

mod config;
mod idle;
#[cfg(test)]
mod tests;

pub use config::{Configured, PATH as CONFIG_PATH};
pub use idle::{Calls, Idle, Step};

use idle::Busy;

use std::future::Future;

use zbus::message::{Flags, Header};
use zbus::proxy::MethodFlags;
use zbus::{Connection, fdo, interface};

use crate::apply::{self, ApplyError, Left, Options, Outcome, Plan};
use crate::daemon::{
    Daemon, Device, DeviceHandle, DeviceTarget, Error, InsertedDevicePolicy, Parameter,
    ParameterName, Result, call_on,
};
use crate::devices::text::sanitize;
use crate::guard::{Fate, fate};
use crate::rule::{Rule, Target};

/// The helper's well-known name on the system bus, activatable.
pub const BUS_NAME: &str = "dev.marcosfarias.UsbguardGui.Helper1";
/// Where its one object lives.
pub const OBJECT_PATH: &str = "/dev/marcosfarias/UsbguardGui/Helper1";
/// Its one interface.
pub const INTERFACE: &str = "dev.marcosfarias.UsbguardGui.Helper1";
/// The polkit action a caller needs: yes for the active session, no otherwise.
pub const ACTION: &str = "dev.marcosfarias.UsbguardGui.protect";
/// The polkit action for applying a rule change: `auth_admin` for the active session, no
/// otherwise (ADR 0015).
pub const APPLY_ACTION: &str = "dev.marcosfarias.UsbguardGui.apply";
/// The longest label a prompt shows, in characters.
pub const LABEL_LIMIT: usize = crate::presets::NAME_LIMIT;

/// Whether setting `change` only makes protection stricter, while the daemon's
/// `ImplicitPolicyTarget` is `implicit`.
///
/// - `ImplicitPolicyTarget` may go to `block` or `reject`, never `allow` (that is Paused).
/// - `InsertedDevicePolicy` may go to `block` or `reject` (Locked) at any time, and to
///   `apply-policy` (leaving Locked) only while a device no rule matches is not allowed, so the
///   policy decides and unknown devices stay out. `keep` lets a new device keep what the kernel gave
///   it, which is loosening.
#[must_use]
pub const fn protective(change: Parameter, implicit: DeviceTarget) -> bool {
    match change {
        Parameter::ImplicitPolicyTarget(target) => !matches!(target, DeviceTarget::Allow),
        Parameter::InsertedDevicePolicy(
            InsertedDevicePolicy::Block | InsertedDevicePolicy::Reject,
        ) => true,
        Parameter::InsertedDevicePolicy(InsertedDevicePolicy::ApplyPolicy) => {
            !matches!(implicit, DeviceTarget::Allow)
        }
        Parameter::InsertedDevicePolicy(InsertedDevicePolicy::Keep) => false,
    }
}

/// Whether the helper sets `change`: [`protective`], and no looser than what the administrator
/// `configured` (ADR 0014).
#[must_use]
pub const fn permitted(change: Parameter, implicit: DeviceTarget, configured: Configured) -> bool {
    protective(change, implicit) && configured.permits(change)
}

/// Whether blocking `device` only brings it in line with the policy: Paused is not on
/// (`implicit` is not `allow`) and the rules, evaluated as the daemon would for a device plugged in
/// now, are certain to block or reject it. That includes a device whose first applying rule is a
/// `match` or `device` rule: the daemon takes that rule, cannot apply it and rejects the device
/// (see [`crate::guard`]). A device a rule allows, or may allow under a condition that cannot be
/// evaluated here, is not blockable, so the helper cannot take away a keyboard the policy lets in.
#[must_use]
pub fn blockable(device: &Device, rules: &[Rule], implicit: DeviceTarget) -> bool {
    implicit != DeviceTarget::Allow && fate(device, rules, implicit) == Fate::Lost
}

/// What the prompt for a rule change names, as polkit's details (`$(label)`, `$(added)`,
/// `$(removed)`, `$(devices)` in the action's message). The counts are the helper's own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Details {
    pub label: String,
    pub added: usize,
    pub removed: usize,
    pub devices: usize,
}

impl Details {
    /// The details of applying `plan`, under the caller's `label` cleaned and cut to
    /// [`LABEL_LIMIT`].
    #[must_use]
    pub fn of(label: &str, plan: &Plan) -> Self {
        Self {
            label: sanitize(label, LABEL_LIMIT),
            added: plan.append.len(),
            removed: plan.remove.len(),
            devices: plan.devices.len(),
        }
    }

    /// As polkit takes them.
    #[must_use]
    pub fn pairs(&self) -> [(&'static str, String); 4] {
        [
            ("label", self.label.clone()),
            ("added", self.added.to_string()),
            ("removed", self.removed.to_string()),
            ("devices", self.devices.to_string()),
        ]
    }
}

/// Who may ask the helper: polkit, asked about [`ACTION`] or [`APPLY_ACTION`] for the caller's bus
/// name.
pub trait Authority {
    /// Whether `sender` (a unique bus name, empty when the bus gave none) may use the helper.
    /// Never prompts: an action that needs a password is a no here.
    fn allows(&self, sender: &str) -> impl Future<Output = Result<bool>> + Send;

    /// Whether `sender` could apply a rule change at all ([`APPLY_ACTION`]): allowed already, or
    /// after a password prompt. Never prompts. A no is a caller polkit would never allow.
    fn may_apply(&self, sender: &str) -> impl Future<Output = Result<bool>> + Send;

    /// Whether `sender` may apply the rule change `details` describes ([`APPLY_ACTION`]). Prompts
    /// only when `interactive` (the call allowed interactive authorization); a dismissed prompt is
    /// a no.
    fn authorizes(
        &self,
        sender: &str,
        details: &Details,
        interactive: bool,
    ) -> impl Future<Output = Result<bool>> + Send;
}

/// How the helper reaches the daemon: anew for every call, since the daemon may restart between two.
pub trait Reach {
    type Daemon: Daemon + Send + Sync;

    fn daemon(&self) -> impl Future<Output = Result<Self::Daemon>> + Send;

    /// The daemon's configured policy, read anew for every call ([`Configured::STRICTEST`] when
    /// it cannot be read).
    fn configured(&self) -> Configured;
}

/// Sets `change` for `sender` when polkit allows the caller and the value is protective, and
/// returns the value the parameter had. polkit is asked first (it never prompts here), so a caller
/// it refuses learns nothing about the daemon (ADR 0019).
///
/// # Errors
/// [`Error::NotAuthorized`] when polkit says no, whatever the value and the daemon's state;
/// [`Error::Refused`] for a value that is not protective or looser than configured; the daemon's
/// own errors.
pub async fn protect<R: Reach, A: Authority>(
    reach: &R,
    authority: &A,
    sender: &str,
    change: Parameter,
) -> Result<Parameter> {
    let needs_implicit = matches!(
        change,
        Parameter::InsertedDevicePolicy(InsertedDevicePolicy::ApplyPolicy)
    );
    if !authority.allows(sender).await? {
        return Err(Error::NotAuthorized);
    }
    let daemon = reach.daemon().await?;
    let implicit = if needs_implicit {
        match daemon
            .get_parameter(ParameterName::ImplicitPolicyTarget)
            .await?
        {
            Parameter::ImplicitPolicyTarget(target) => target,
            Parameter::InsertedDevicePolicy(_) => {
                return Err(Error::Incompatible(
                    "ImplicitPolicyTarget read as another parameter".to_owned(),
                ));
            }
        }
    } else {
        DeviceTarget::Block
    };
    if !permitted(change, implicit, reach.configured()) {
        return Err(Error::Refused(format!(
            "{}={} would loosen protection or the daemon's configured policy",
            change.name().name(),
            change.value()
        )));
    }
    daemon.set_parameter(change).await
}

/// Blocks `device` for `sender`, for as long as it stays connected (no rule is written), when
/// polkit allows the caller and [`blockable`] says the policy would not let it in. A device that is
/// blocked already is left as it is. polkit is asked first (it never prompts here), so a caller it
/// refuses learns nothing about the devices or the rules (ADR 0019).
///
/// # Errors
/// [`Error::NotAuthorized`] when polkit says no, whatever the device; [`Error::Refused`] for a
/// device that is not connected or not blockable; the daemon's own errors, also when a rule cannot
/// be read (then nothing can be said about the device).
pub async fn block<R: Reach, A: Authority>(
    reach: &R,
    authority: &A,
    sender: &str,
    device: DeviceHandle,
) -> Result<()> {
    if !authority.allows(sender).await? {
        return Err(Error::NotAuthorized);
    }
    let daemon = reach.daemon().await?;
    let Some(found) =
        crate::daemon::readable(daemon.list_devices(&Rule::new(Target::Match)).await?)?
            .into_iter()
            .find(|d| d.handle == device)
    else {
        return Err(Error::Refused(format!("no device {device} is connected")));
    };
    if found.target != DeviceTarget::Allow {
        return Ok(());
    }
    let Parameter::ImplicitPolicyTarget(implicit) = daemon
        .get_parameter(ParameterName::ImplicitPolicyTarget)
        .await?
    else {
        return Err(Error::Incompatible(
            "ImplicitPolicyTarget read as another parameter".to_owned(),
        ));
    };
    let rules: Vec<Rule> = daemon
        .list_rules(None)
        .await?
        .into_iter()
        .map(|r| r.rule)
        .collect();
    if !blockable(&found, &rules, implicit) {
        return Err(Error::Refused(format!(
            "device {device} is one the policy may let in"
        )));
    }
    daemon
        .apply_device_policy(device, DeviceTarget::Block, false)
        .await
        .map(|_| ())
}

fn unchanged(cause: Error) -> ApplyError {
    ApplyError::Daemon {
        cause,
        left: Left::Unchanged,
        prompts: 0,
    }
}

/// Refuses a `sender` polkit would never let apply a rule change, without a prompt and before the
/// daemon is reached, so the answer says nothing about the daemon's state (ADR 0019).
async fn could_apply<A: Authority>(
    authority: &A,
    sender: &str,
) -> std::result::Result<(), ApplyError> {
    if authority.may_apply(sender).await.map_err(unchanged)? {
        Ok(())
    } else {
        Err(unchanged(Error::NotAuthorized))
    }
}

/// Applies `request` for `sender` on `daemon`: polkit first, without a prompt, about whether the
/// caller could apply a change at all ([`Authority::may_apply`]); then [`apply::check`], so a
/// refused change costs no prompt; then polkit about [`APPLY_ACTION`] with the [`Details`],
/// prompting only when `interactive`; then [`apply::recheck`], since the rules, Paused or the
/// devices may have changed while the prompt was open; then [`apply::write`]. A change with nothing
/// to write prompts nobody.
///
/// # Errors
/// [`ApplyError::Lockout`]; [`ApplyError::Daemon`] with [`Left::Unchanged`] for a refusal or when
/// polkit says no ([`Error::NotAuthorized`]), with [`Left::Interrupted`] when a write failed after
/// another went through.
pub async fn apply_rules_on<D: Daemon, A: Authority>(
    daemon: &D,
    authority: &A,
    sender: &str,
    interactive: bool,
    label: &str,
    request: &apply::Request,
) -> std::result::Result<Outcome, ApplyError> {
    could_apply(authority, sender).await?;
    apply_for_allowed(daemon, authority, sender, interactive, label, request).await
}

/// [`apply_rules_on`] from its checks on, for a caller [`could_apply`] let through.
async fn apply_for_allowed<D: Daemon, A: Authority>(
    daemon: &D,
    authority: &A,
    sender: &str,
    interactive: bool,
    label: &str,
    request: &apply::Request,
) -> std::result::Result<Outcome, ApplyError> {
    let plan = apply::check(daemon, request).await?;
    if plan.is_empty() {
        return Ok(Outcome::default());
    }
    let details = Details::of(label, &plan);
    if !authority
        .authorizes(sender, &details, interactive)
        .await
        .map_err(unchanged)?
    {
        return Err(unchanged(Error::NotAuthorized));
    }
    let plan = apply::recheck(daemon, request, &plan).await?;
    apply::write(daemon, &plan).await
}

/// [`apply_rules_on`] with the daemon `reach` gives, reached only for a caller polkit could allow.
///
/// # Errors
/// As [`apply_rules_on`]; [`Left::Unchanged`] when the daemon cannot be reached.
pub async fn apply_rules<R: Reach, A: Authority>(
    reach: &R,
    authority: &A,
    sender: &str,
    interactive: bool,
    label: &str,
    request: &apply::Request,
) -> std::result::Result<Outcome, ApplyError> {
    could_apply(authority, sender).await?;
    let daemon = reach.daemon().await.map_err(unchanged)?;
    apply_for_allowed(&daemon, authority, sender, interactive, label, request).await
}

/// The helper's interface on the bus: `SetParameter(name, value) -> previous`, with the daemon's
/// own names and values, `BlockDevice(id)`, with the daemon's device id, and
/// `ApplyRules(label, expected, target, other_inputs, allow_lockout) -> (appended, removed,
/// devices_updated, devices_gone)`, with rule sets one rule per string.
pub struct Service<R, A> {
    reach: R,
    authority: A,
    /// Called as each call starts and ends, also one that is dropped or panics, so the helper
    /// knows when it is idle ([`Calls::note`]).
    activity: Box<dyn Fn(bool) + Send + Sync>,
}

impl<R, A> Service<R, A> {
    pub fn new(reach: R, authority: A, activity: impl Fn(bool) + Send + Sync + 'static) -> Self {
        Self {
            reach,
            authority,
            activity: Box::new(activity),
        }
    }
}

fn to_fdo(error: Error) -> fdo::Error {
    match error {
        Error::NotAuthorized => fdo::Error::AccessDenied("not authorized".to_owned()),
        Error::NotRunning | Error::NotReady => {
            fdo::Error::NoServer("the USBGuard daemon is not running".to_owned())
        }
        Error::Refused(why)
        | Error::Incompatible(why)
        | Error::Unreadable(why)
        | Error::Other(why) => fdo::Error::Failed(why),
    }
}

/// An [`ApplyError`] on the bus. A change left unfinished is `IOError`, so the app keeps its
/// journal; everything else wrote nothing and keeps the names of [`to_fdo`] (a lock-out is a
/// refusal).
fn apply_to_fdo(error: ApplyError) -> fdo::Error {
    match error {
        ApplyError::Daemon {
            cause,
            left: Left::Unchanged,
            ..
        } => to_fdo(cause),
        ApplyError::Daemon {
            cause,
            left: Left::Interrupted,
            ..
        } => fdo::Error::IOError(format!("{cause}; the change was left unfinished")),
        ApplyError::Rejected {
            rule,
            reason,
            left: Left::Unchanged,
            ..
        } => fdo::Error::Failed(format!("{reason}{REJECTED_RULE}{rule}")),
        ApplyError::Rejected {
            rule,
            reason,
            left: Left::Interrupted,
            ..
        } => fdo::Error::IOError(format!("{reason}{UNFINISHED}{REJECTED_RULE}{rule}")),
        other => fdo::Error::Failed(other.to_string()),
    }
}

/// Ends the message of a rule the daemon rejected, before the rule itself: a rule in canonical
/// form has no line break, so the last one starts it.
const REJECTED_RULE: &str = "\nrejected rule: ";
const UNFINISHED: &str = "; the change was left unfinished";

/// The reason and the rule of a rule the daemon rejected, from the helper's error message.
fn rejected_on_wire(message: &str) -> Option<(String, Rule)> {
    let (reason, rule) = message.rsplit_once(REJECTED_RULE)?;
    let rule = rule.parse().ok()?;
    let reason = reason
        .strip_prefix("org.freedesktop.DBus.Error.IOError: ")
        .unwrap_or(reason);
    let reason = reason.strip_suffix(UNFINISHED).unwrap_or(reason);
    Some((reason.to_owned(), rule))
}

fn wire_count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

#[interface(name = "dev.marcosfarias.UsbguardGui.Helper1")]
impl<R, A> Service<R, A>
where
    R: Reach + Send + Sync + 'static,
    A: Authority + Send + Sync + 'static,
{
    /// Sets one of the daemon's parameters to a protective value and returns the value it had.
    async fn set_parameter(
        &self,
        #[zbus(header)] header: Header<'_>,
        name: String,
        value: String,
    ) -> fdo::Result<String> {
        let _busy = Busy::new(&*self.activity);
        let sender = header.sender().map_or_default(ToString::to_string);
        let result = match ParameterName::from_name(&name).and_then(|n| Parameter::parse(n, &value))
        {
            None => Err(Error::Refused(format!(
                "unknown parameter or value {name}={value}"
            ))),
            Some(change) => protect(&self.reach, &self.authority, &sender, change).await,
        };
        result.map(|old| old.value().to_owned()).map_err(to_fdo)
    }

    /// Blocks a connected device that the policy would not let in, until it is unplugged.
    async fn block_device(&self, #[zbus(header)] header: Header<'_>, id: u32) -> fdo::Result<()> {
        let _busy = Busy::new(&*self.activity);
        let sender = header.sender().map_or_default(ToString::to_string);
        let result = block(&self.reach, &self.authority, &sender, DeviceHandle(id)).await;
        result.map_err(to_fdo)
    }

    /// Moves the rules from `expected` to `target` behind one password prompt that names `label`.
    async fn apply_rules(
        &self,
        #[zbus(header)] header: Header<'_>,
        label: String,
        expected: Vec<String>,
        target: Vec<String>,
        other_inputs: u32,
        allow_lockout: bool,
    ) -> fdo::Result<(u32, u32, u32, Vec<u32>)> {
        let _busy = Busy::new(&*self.activity);
        let sender = header.sender().map_or_default(ToString::to_string);
        let interactive = header
            .primary()
            .flags()
            .contains(Flags::ALLOW_INTERACTIVE_AUTH);
        let options = Options {
            other_inputs: usize::try_from(other_inputs).unwrap_or(usize::MAX),
            allow_lockout,
            through_helper: true,
        };
        let result = match apply::Request::parse(&expected, &target, options) {
            Err(refused) => Err(unchanged(refused)),
            Ok(request) => {
                apply_rules(
                    &self.reach,
                    &self.authority,
                    &sender,
                    interactive,
                    &label,
                    &request,
                )
                .await
            }
        };
        result.map_err(apply_to_fdo).map(|o| {
            (
                wire_count(o.appended),
                wire_count(o.removed),
                wire_count(o.devices_updated),
                o.devices_gone.iter().map(|d| d.0).collect(),
            )
        })
    }
}

/// polkit on the system bus, asked without letting it prompt.
pub struct Polkit {
    conn: Connection,
}

impl Polkit {
    #[must_use]
    pub const fn new(conn: Connection) -> Self {
        Self { conn }
    }
}

impl Polkit {
    /// `CheckAuthorization` of `action` for `sender`, with `details`; may prompt when `interactive`.
    /// Returns whether the caller is authorized, and whether it could be after a prompt
    /// (`is_challenge`).
    async fn check(
        &self,
        sender: &str,
        action: &str,
        details: std::collections::HashMap<&str, String>,
        interactive: bool,
    ) -> Result<(bool, bool)> {
        if sender.is_empty() {
            return Ok((false, false));
        }
        let subject = (
            "system-bus-name",
            std::collections::HashMap::from([("name", zbus::Variant::from(sender))]),
        );
        // AllowUserInteraction is flag 1
        let flags = u32::from(interactive);
        let (allowed, challenge, _details): (
            bool,
            bool,
            std::collections::HashMap<String, String>,
        ) = call_on(
            &self.conn,
            "org.freedesktop.PolicyKit1",
            "/org/freedesktop/PolicyKit1/Authority",
            "org.freedesktop.PolicyKit1.Authority",
            "CheckAuthorization",
            MethodFlags::empty(),
            &(subject, action, details, flags, ""),
        )
        .await?;
        Ok((allowed, challenge))
    }
}

impl Authority for Polkit {
    async fn allows(&self, sender: &str) -> Result<bool> {
        let (allowed, _) = self
            .check(sender, ACTION, std::collections::HashMap::new(), false)
            .await?;
        Ok(allowed)
    }

    async fn may_apply(&self, sender: &str) -> Result<bool> {
        let (allowed, challenge) = self
            .check(
                sender,
                APPLY_ACTION,
                std::collections::HashMap::new(),
                false,
            )
            .await?;
        Ok(allowed || challenge)
    }

    async fn authorizes(&self, sender: &str, details: &Details, interactive: bool) -> Result<bool> {
        let details = details.pairs().into_iter().collect();
        let (allowed, _) = self
            .check(sender, APPLY_ACTION, details, interactive)
            .await?;
        Ok(allowed)
    }
}

/// What the app changes protection through when nobody may be asked for a password: the helper.
pub trait Tightener {
    /// Sets a protective value without a prompt and returns the value it had.
    fn set(&self, change: Parameter) -> impl Future<Output = Result<Parameter>>;

    /// Blocks a connected device the policy would not let in, without a prompt.
    fn block(&self, device: DeviceHandle) -> impl Future<Output = Result<()>>;
}

/// The helper on the system bus, as [`set`] reaches it.
#[derive(Clone, Debug)]
pub struct HelperClient {
    conn: Connection,
}

impl HelperClient {
    #[must_use]
    pub const fn new(conn: Connection) -> Self {
        Self { conn }
    }
}

impl Tightener for HelperClient {
    fn set(&self, change: Parameter) -> impl Future<Output = Result<Parameter>> {
        set(&self.conn, change)
    }

    fn block(&self, device: DeviceHandle) -> impl Future<Output = Result<()>> {
        block_device(&self.conn, device)
    }
}

impl apply::Helper for HelperClient {
    fn apply_rules(
        &self,
        label: &str,
        expected: &[Rule],
        target: &[Rule],
        options: Options,
    ) -> impl Future<Output = std::result::Result<Outcome, ApplyError>> {
        apply_rules_through(&self.conn, label, expected, target, options)
    }
}

/// Whether the helper is installed: its name has an owner or the system bus can activate it.
///
/// # Errors
/// The bus's own errors.
pub async fn installed(conn: &Connection) -> Result<bool> {
    let (bus, path) = ("org.freedesktop.DBus", "/org/freedesktop/DBus");
    let owned: bool = call_on(
        conn,
        bus,
        path,
        bus,
        "NameHasOwner",
        MethodFlags::empty(),
        &(BUS_NAME,),
    )
    .await?;
    if owned {
        return Ok(true);
    }
    let names: Vec<String> = call_on(
        conn,
        bus,
        path,
        bus,
        "ListActivatableNames",
        MethodFlags::empty(),
        &(),
    )
    .await?;
    Ok(names.iter().any(|n| n == BUS_NAME))
}

/// Asks the helper on `conn` to set `change`, starting it if needed, and returns the value the
/// parameter had. Never prompts.
///
/// # Errors
/// [`Error::Refused`] for a value that would loosen protection or the daemon's configured policy; [`Error::NotAuthorized`] when
/// polkit does not allow this session; [`Error::NotRunning`] when the helper is not installed or
/// the daemon is not running.
pub async fn set(conn: &Connection, change: Parameter) -> Result<Parameter> {
    let old: String = call_on(
        conn,
        BUS_NAME,
        OBJECT_PATH,
        INTERFACE,
        "SetParameter",
        MethodFlags::empty(),
        &(change.name().name(), change.value()),
    )
    .await?;
    Parameter::parse(change.name(), &old)
        .ok_or_else(|| Error::Incompatible(format!("the helper returned {old:?}")))
}

/// Asks the helper on `conn` to block `device`, starting it if needed. Never prompts.
///
/// # Errors
/// [`Error::Refused`] for a device that is gone or that the policy may let in;
/// [`Error::NotAuthorized`] when polkit does not allow this session; [`Error::NotRunning`] when the
/// helper is not installed or the daemon is not running.
pub async fn block_device(conn: &Connection, device: DeviceHandle) -> Result<()> {
    call_on(
        conn,
        BUS_NAME,
        OBJECT_PATH,
        INTERFACE,
        "BlockDevice",
        MethodFlags::empty(),
        &(device.0,),
    )
    .await
}

/// Asks the helper on `conn` to move the rules from `expected` to `target`, starting it if needed.
/// The call allows interactive authorization and has no timeout: the password prompt waits for
/// the user. The outcome counts one prompt.
///
/// # Errors
/// [`ApplyError::Daemon`]: with [`Left::Unchanged`] for a refusal ([`Error::Refused`]), a dismissed
/// or refused prompt ([`Error::NotAuthorized`]) or a helper without the method
/// ([`Error::Incompatible`]); with [`Left::Interrupted`] for anything else, since the helper may
/// have written before the answer was lost.
pub async fn apply_rules_through(
    conn: &Connection,
    label: &str,
    expected: &[Rule],
    target: &[Rule],
    options: Options,
) -> std::result::Result<Outcome, ApplyError> {
    let lines = |rules: &[Rule]| rules.iter().map(ToString::to_string).collect::<Vec<_>>();
    let answer: Result<(u32, u32, u32, Vec<u32>)> = call_on(
        conn,
        BUS_NAME,
        OBJECT_PATH,
        INTERFACE,
        "ApplyRules",
        MethodFlags::ALLOW_INTERACTIVE_AUTH,
        &(
            label,
            lines(expected),
            lines(target),
            u32::try_from(options.other_inputs).unwrap_or(u32::MAX),
            options.allow_lockout,
        ),
    )
    .await;
    let count = |n: u32| usize::try_from(n).unwrap_or(usize::MAX);
    match answer {
        Ok((appended, removed, devices_updated, gone)) => Ok(Outcome {
            prompts: 1,
            appended: count(appended),
            removed: count(removed),
            devices_updated: count(devices_updated),
            devices_gone: gone.into_iter().map(DeviceHandle).collect(),
        }),
        Err(cause) => {
            let left = if matches!(
                cause,
                Error::Refused(_) | Error::NotAuthorized | Error::Incompatible(_)
            ) {
                Left::Unchanged
            } else {
                Left::Interrupted
            };
            // why: only a refusal from polkit, or a failure after it, means the user was asked
            let prompts = usize::from(!matches!(cause, Error::Refused(_) | Error::Incompatible(_)));
            let rejected = match &cause {
                Error::Refused(message) | Error::Other(message) => rejected_on_wire(message),
                _ => None,
            };
            Err(match rejected {
                Some((reason, rule)) => ApplyError::Rejected {
                    rule,
                    reason,
                    left,
                    // why: the daemon is reached only after polkit said yes
                    prompts: 1,
                },
                None => ApplyError::Daemon {
                    cause,
                    left,
                    prompts,
                },
            })
        }
    }
}
