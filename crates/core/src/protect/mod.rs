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
//! [`APPLY_ACTION`] (`auth_admin`, with the change's counts as details), then writes as root.
//! And it keeps the machine's saved presets (ADR 0020, the module `presets` here): it lists and
//! reads them for the active session, and saves, renames, deletes and applies one behind a
//! password prompt that names the preset as the store holds it.
//!
//! A caller polkit would never allow gets no answer about the daemon's state (ADR 0019): every
//! method asks polkit, without a prompt, before it reaches the daemon.
//!
//! [`protect`], [`block`] and [`apply_rules`] are the whole rule, over the [`Daemon`] and
//! [`Authority`] seams so the tests run it against the fake daemon; [`Service`] puts it on D-Bus;
//! [`installed`], [`set`], [`block_device`] and [`HelperClient`] are the app's side.

// why: the root helper runs this module; a panic there is a denial of service
#![cfg_attr(not(test), deny(clippy::indexing_slicing))]

mod config;
mod idle;
mod keep;
mod presets;
mod proxy;
mod root_file;
mod state;
#[cfg(test)]
mod tests;
mod timer;

pub use config::{Configured, PATH as CONFIG_PATH};
pub use idle::{Calls, Idle, Step};
pub use keep::{
    HOLD_FILE, Keeping, PAUSE_ACTION, READ_STATE_ACTION, RUN_DIRECTORY, STATE_FILE, Verdict,
    end_paused, end_value, judge, lock_for_screen, pause, read_state as read_state_for,
    set_active_preset, settle, unlock_for_screen,
};
pub use presets::{
    Listed, apply_preset, delete_preset, delete_preset_through, list_presets, read_preset,
    rename_preset, rename_preset_through, save_preset, save_preset_through, saved_presets,
};
pub use root_file::RootFile;
pub use timer::{END_UNIT, Systemd, TIMER_UNIT, booted, calendar};

pub use state::{
    HelperState, STATE_CHANGED, end_paused_through, from_wire, lock_for_screen_through,
    pause_through, read_state, set_active_preset_through, settle_through, state_changes, to_wire,
    unlock_for_screen_through,
};

use idle::Busy;

use std::collections::HashMap;
use std::future::Future;

use zbus::message::{Flags, Header};
use zbus::object_server::SignalEmitter;
use zbus::proxy::MethodFlags;
use zbus::{Connection, OwnedVariant, fdo, interface};

use crate::apply::{self, ApplyError, Left, Options, Outcome, Plan};
use crate::daemon::{
    Daemon, Device, DeviceHandle, DeviceTarget, Error, InsertedDevicePolicy, Parameter,
    ParameterName, Result, call_on, wire,
};
use crate::devices::text::sanitize;
use crate::guard::{Fate, fate};
use crate::presets::PresetStore;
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
/// The polkit action for reading the saved presets: yes for the active session, no otherwise (ADR
/// 0020).
pub const READ_PRESETS_ACTION: &str = "dev.marcosfarias.UsbguardGui.read-presets";
/// The polkit actions for changing the saved presets and applying one: `auth_admin` for the
/// active session, no otherwise (ADR 0020).
pub const SAVE_PRESET_ACTION: &str = "dev.marcosfarias.UsbguardGui.save-preset";
/// Saving a preset the store does not hold yet: a prompt of its own wording (ADR 0022).
pub const SAVE_NEW_PRESET_ACTION: &str = "dev.marcosfarias.UsbguardGui.save-new-preset";
pub const RENAME_PRESET_ACTION: &str = "dev.marcosfarias.UsbguardGui.rename-preset";
pub const DELETE_PRESET_ACTION: &str = "dev.marcosfarias.UsbguardGui.delete-preset";
pub const APPLY_PRESET_ACTION: &str = "dev.marcosfarias.UsbguardGui.apply-preset";
/// The longest name a prompt shows, in characters.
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

/// What a prompt is about: the polkit action, and the details its message names (`$(name)`,
/// `$(added)` and so on). Every value is the helper's own: a name as the store holds it, counts it
/// computed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Details {
    pub action: &'static str,
    pub pairs: Vec<(&'static str, String)>,
}

impl Details {
    /// No details: a check that only asks whether the caller may.
    #[must_use]
    pub const fn none(action: &'static str) -> Self {
        Self {
            action,
            pairs: Vec::new(),
        }
    }

    /// The details of applying `plan`: `added`, `allowing` (how many of the added rules allow),
    /// `removed` and `devices`, after the preset's `name` when there is one. `ApplyRules` has
    /// none: the caller's label is never shown (ADR 0020).
    #[must_use]
    pub fn of_change(action: &'static str, name: Option<&str>, plan: &Plan) -> Self {
        let allowing = plan
            .append
            .iter()
            .filter(|rule| rule.target() == Target::Allow)
            .count();
        let mut pairs = Vec::new();
        if let Some(name) = name {
            pairs.push(("name", shown(name)));
        }
        pairs.extend([
            ("added", plan.append.len().to_string()),
            ("allowing", allowing.to_string()),
            ("removed", plan.remove.len().to_string()),
            ("devices", plan.devices.len().to_string()),
        ]);
        Self { action, pairs }
    }

    /// The value of `key`, if the details have one.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&str> {
        self.pairs
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, v)| v.as_str())
    }
}

/// A name as a prompt shows it: cleaned and cut to [`LABEL_LIMIT`].
fn shown(name: &str) -> String {
    sanitize(name, LABEL_LIMIT)
}

/// Who may ask the helper: polkit, asked about one of the helper's actions for the caller's bus
/// name.
pub trait Authority {
    /// Whether `sender` (a unique bus name, empty when the bus gave none) may turn protection back
    /// on ([`ACTION`]). Never prompts: an action that needs a password is a no here.
    fn allows(&self, sender: &str) -> impl Future<Output = Result<bool>> + Send;

    /// Whether `sender` could be allowed `action` at all: allowed already, or after a password
    /// prompt. Never prompts. A no is a caller polkit would never allow.
    fn may(&self, sender: &str, action: &'static str) -> impl Future<Output = Result<bool>> + Send;

    /// Whether `sender` may do what `details` describes. Prompts only when `interactive` (the call
    /// allowed interactive authorization); a dismissed prompt is a no.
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

    /// The time, in seconds since the epoch.
    fn now(&self) -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_secs())
    }

    /// Whether there is a timer to keep the deadline of Paused (systemd runs): without one Paused
    /// is not offered (ADR 0025).
    fn can_schedule(&self) -> bool {
        false
    }

    /// Has the timer end Paused at `deadline` (seconds since the epoch), `length` seconds from
    /// now, replacing the one there is.
    fn schedule(&self, deadline: u64, length: u64) -> impl Future<Output = Result<()>> + Send {
        let _ = (deadline, length);
        std::future::ready(Err(Error::Refused(
            "there is no timer to keep the deadline".to_owned(),
        )))
    }

    /// Removes the timer; none is fine.
    fn unschedule(&self) -> impl Future<Output = Result<()>> + Send {
        std::future::ready(Ok(()))
    }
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

/// Refuses a `sender` polkit would never allow `action`, without a prompt and before the daemon
/// or the store is reached, so the answer says nothing about their state (ADR 0019).
async fn could_apply<A: Authority>(
    authority: &A,
    sender: &str,
    action: &'static str,
) -> std::result::Result<(), ApplyError> {
    if authority.may(sender, action).await.map_err(unchanged)? {
        Ok(())
    } else {
        Err(unchanged(Error::NotAuthorized))
    }
}

/// Applies `request` for `sender` on `daemon`: polkit first, without a prompt, about whether the
/// caller could apply a change at all ([`Authority::may`]); then [`apply::check`], so a refused
/// change costs no prompt; then polkit about [`APPLY_ACTION`] with the [`Details`] (the counts,
/// never `label`: ADR 0020), prompting only when `interactive`; then [`apply::recheck`], since the
/// rules, Paused or the devices may have changed while the prompt was open; then [`apply::write`].
/// A change with nothing to write prompts nobody. `label` is the caller's word and shown nowhere.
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
    _label: &str,
    request: &apply::Request,
) -> std::result::Result<Outcome, ApplyError> {
    could_apply(authority, sender, APPLY_ACTION).await?;
    let ask = Ask {
        action: APPLY_ACTION,
        name: None,
        sender,
        interactive,
    };
    apply_for_allowed(daemon, authority, &ask, request, || Ok(())).await
}

/// Who asks for a rule change and what its prompt names: the action, and the preset's stored name
/// for `ApplyPreset`.
struct Ask<'a> {
    action: &'static str,
    name: Option<&'a str>,
    sender: &'a str,
    interactive: bool,
}

/// [`apply_rules_on`] from its checks on, for a caller [`could_apply`] let through. `after_prompt`
/// runs once the prompt is answered yes, before the second look at the daemon: `ApplyPreset` reads
/// the store again there.
async fn apply_for_allowed<D: Daemon, A: Authority>(
    daemon: &D,
    authority: &A,
    ask: &Ask<'_>,
    request: &apply::Request,
    after_prompt: impl FnOnce() -> Result<()>,
) -> std::result::Result<Outcome, ApplyError> {
    let plan = apply::check(daemon, request).await?;
    if plan.is_empty() {
        return Ok(Outcome::default());
    }
    let details = Details::of_change(ask.action, ask.name, &plan);
    if !authority
        .authorizes(ask.sender, &details, ask.interactive)
        .await
        .map_err(unchanged)?
    {
        return Err(unchanged(Error::NotAuthorized));
    }
    after_prompt().map_err(unchanged)?;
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
    _label: &str,
    request: &apply::Request,
) -> std::result::Result<Outcome, ApplyError> {
    could_apply(authority, sender, APPLY_ACTION).await?;
    let daemon = reach.daemon().await.map_err(unchanged)?;
    let ask = Ask {
        action: APPLY_ACTION,
        name: None,
        sender,
        interactive,
    };
    apply_for_allowed(&daemon, authority, &ask, request, || Ok(())).await
}

/// The helper's interface on the bus: `SetParameter(name, value) -> previous`, with the daemon's
/// own names and values, `BlockDevice(id)`, with the daemon's device id, and
/// `ApplyRules(label, expected, target, other_inputs, allow_lockout) -> (appended, removed,
/// devices_updated, devices_gone)`, with rule sets one rule per string; and the preset store's
/// `ListPresets`, `ReadPreset`, `SavePreset`, `RenamePreset`, `DeletePreset` and `ApplyPreset`
/// (ADR 0020), once [`Service::with_store`] gave it one.
pub struct Service<R, A> {
    reach: R,
    authority: A,
    store: Option<PresetStore>,
    /// The hold and the active preset (ADR 0025), once [`Service::with_keeping`] gave them.
    keeping: Option<Keeping>,
    /// Called as each call starts and ends, also one that is dropped or panics, so the helper
    /// knows when it is idle ([`Calls::note`]).
    activity: Box<dyn Fn(bool) + Send + Sync>,
}

impl<R, A> Service<R, A> {
    pub fn new(reach: R, authority: A, activity: impl Fn(bool) + Send + Sync + 'static) -> Self {
        Self {
            reach,
            authority,
            store: None,
            keeping: None,
            activity: Box::new(activity),
        }
    }

    /// The service with the preset store `store`.
    #[must_use]
    pub fn with_store(self, store: PresetStore) -> Self {
        Self {
            store: Some(store),
            ..self
        }
    }

    /// The service that keeps the hold and the active preset in `keeping`.
    #[must_use]
    pub fn with_keeping(self, keeping: Keeping) -> Self {
        Self {
            keeping: Some(keeping),
            ..self
        }
    }

    fn keeping(&self) -> Result<&Keeping> {
        self.keeping
            .as_ref()
            .ok_or_else(|| Error::Refused("this helper keeps no state".to_owned()))
    }

    fn store(&self) -> Result<&PresetStore> {
        self.store
            .as_ref()
            .ok_or_else(|| Error::Refused("this helper keeps no presets".to_owned()))
    }
}

impl<R, A> Service<R, A>
where
    R: Reach + Send + Sync + 'static,
    A: Authority + Send + Sync + 'static,
{
    /// Emits `StateChanged` when the hold or the active preset changed.
    async fn announce(&self, emitter: &SignalEmitter<'_>) {
        if self.keeping.as_ref().is_some_and(Keeping::take_changed)
            && let Err(error) = Self::state_changed(emitter).await
        {
            log::warn!("cannot announce a change of the state: {error}");
        }
    }
}

fn sender_of(header: &Header<'_>) -> String {
    header.sender().map_or_default(ToString::to_string)
}

fn interactive_of(header: &Header<'_>) -> bool {
    header
        .primary()
        .flags()
        .contains(Flags::ALLOW_INTERACTIVE_AUTH)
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
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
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
            // a protective ImplicitPolicyTarget ends a running Paused, as EndPaused does
            Some(change @ Parameter::ImplicitPolicyTarget(_)) => match &self.keeping {
                Some(keeping) => {
                    keep::set_implicit(&self.reach, &self.authority, keeping, &sender, change).await
                }
                None => protect(&self.reach, &self.authority, &sender, change).await,
            },
            Some(change) => protect(&self.reach, &self.authority, &sender, change).await,
        };
        self.announce(&emitter).await;
        result.map(|old| old.value().to_owned()).map_err(to_fdo)
    }

    /// The hold, whether Paused can be offered, and the active preset (ADR 0025).
    async fn read_state(
        &self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> fdo::Result<HashMap<String, OwnedVariant>> {
        let _busy = Busy::new(&*self.activity);
        let sender = sender_of(&header);
        let result = match self.keeping() {
            Ok(keeping) => keep::read_state(&self.reach, &self.authority, keeping, &sender).await,
            Err(error) => Err(error),
        };
        self.announce(&emitter).await;
        result.map(|state| to_wire(&state)).map_err(to_fdo)
    }

    /// Starts Paused for `minutes` (5, 15 or 60) behind a password prompt, or gives a running one
    /// a new deadline; returns the deadline in seconds since the epoch.
    async fn pause(
        &self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
        minutes: u32,
    ) -> fdo::Result<u64> {
        let _busy = Busy::new(&*self.activity);
        let (sender, interactive) = (sender_of(&header), interactive_of(&header));
        let result = match self.keeping() {
            Ok(keeping) => {
                keep::pause(
                    &self.reach,
                    &self.authority,
                    keeping,
                    (&sender, interactive),
                    minutes,
                )
                .await
            }
            Err(error) => Err(error),
        };
        self.announce(&emitter).await;
        result.map_err(to_fdo)
    }

    /// Ends Paused now; with no Paused it changes nothing.
    async fn end_paused(
        &self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> fdo::Result<()> {
        let _busy = Busy::new(&*self.activity);
        let sender = sender_of(&header);
        let result = match self.keeping() {
            Ok(keeping) => keep::end_paused(&self.reach, &self.authority, keeping, &sender).await,
            Err(error) => Err(error),
        };
        self.announce(&emitter).await;
        result.map_err(to_fdo)
    }

    /// Locked while the screen is locked.
    async fn lock_for_screen(
        &self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> fdo::Result<()> {
        let _busy = Busy::new(&*self.activity);
        let sender = sender_of(&header);
        let result = match self.keeping() {
            Ok(keeping) => {
                keep::lock_for_screen(&self.reach, &self.authority, keeping, &sender).await
            }
            Err(error) => Err(error),
        };
        self.announce(&emitter).await;
        result.map_err(to_fdo)
    }

    /// Leaves the Locked the screen lock switched on.
    async fn unlock_for_screen(
        &self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> fdo::Result<()> {
        let _busy = Busy::new(&*self.activity);
        let sender = sender_of(&header);
        let result = match self.keeping() {
            Ok(keeping) => {
                keep::unlock_for_screen(&self.reach, &self.authority, keeping, &sender).await
            }
            Err(error) => Err(error),
        };
        self.announce(&emitter).await;
        result.map_err(to_fdo)
    }

    /// Forgets an ended hold.
    async fn settle(
        &self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> fdo::Result<()> {
        let _busy = Busy::new(&*self.activity);
        let sender = sender_of(&header);
        let result = match self.keeping() {
            Ok(keeping) => keep::settle(&self.reach, &self.authority, keeping, &sender).await,
            Err(error) => Err(error),
        };
        self.announce(&emitter).await;
        result.map_err(to_fdo)
    }

    /// Makes a saved preset the active one, when its enabled rules are the live policy's.
    async fn set_active_preset(
        &self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
        id: String,
    ) -> fdo::Result<()> {
        let _busy = Busy::new(&*self.activity);
        let sender = sender_of(&header);
        let result = match (self.store(), self.keeping()) {
            (Ok(store), Ok(keeping)) => {
                keep::set_active_preset(
                    &self.reach,
                    store,
                    &self.authority,
                    keeping,
                    (&sender, &id),
                )
                .await
            }
            (Err(error), _) | (_, Err(error)) => Err(error),
        };
        self.announce(&emitter).await;
        result.map_err(to_fdo)
    }

    /// Says that the hold or the active preset changed; a frontend then calls `ReadState`.
    #[zbus(signal)]
    async fn state_changed(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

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
        let (sender, interactive) = (sender_of(&header), interactive_of(&header));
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
        result.map_err(apply_to_fdo).map(|o| outcome_on_wire(&o))
    }

    /// The saved presets: `(id, name, rules, problem)`, `rules` the number of enabled rules and
    /// `problem` empty or why the file is damaged.
    async fn list_presets(
        &self,
        #[zbus(header)] header: Header<'_>,
    ) -> fdo::Result<Vec<(String, String, u32, String)>> {
        let _busy = Busy::new(&*self.activity);
        let sender = sender_of(&header);
        let result = match self.store() {
            Ok(store) => list_presets(store, &self.authority, &sender).await,
            Err(error) => Err(error),
        };
        result.map_err(to_fdo).map(|listed| {
            listed
                .into_iter()
                .map(|l| (l.id, l.name, wire_count(l.rules), l.problem))
                .collect()
        })
    }

    /// One saved preset: its name and its rule text, a disabled rule as a `# off: ` comment.
    async fn read_preset(
        &self,
        #[zbus(header)] header: Header<'_>,
        id: String,
    ) -> fdo::Result<(String, String)> {
        let _busy = Busy::new(&*self.activity);
        let sender = sender_of(&header);
        let result = match self.store() {
            Ok(store) => read_preset(store, &self.authority, &sender, &id).await,
            Err(error) => Err(error),
        };
        result.map_err(to_fdo)
    }

    /// Saves a preset behind a password prompt and returns its id; an empty `id` makes a new one.
    async fn save_preset(
        &self,
        #[zbus(header)] header: Header<'_>,
        id: String,
        name: String,
        rules: String,
    ) -> fdo::Result<String> {
        let _busy = Busy::new(&*self.activity);
        let (sender, interactive) = (sender_of(&header), interactive_of(&header));
        let result = match self.store() {
            Ok(store) => {
                save_preset(
                    store,
                    &self.authority,
                    (&sender, interactive),
                    &id,
                    &name,
                    &rules,
                )
                .await
            }
            Err(error) => Err(error),
        };
        result.map_err(to_fdo)
    }

    /// Renames a saved preset behind a password prompt.
    async fn rename_preset(
        &self,
        #[zbus(header)] header: Header<'_>,
        id: String,
        name: String,
    ) -> fdo::Result<()> {
        let _busy = Busy::new(&*self.activity);
        let (sender, interactive) = (sender_of(&header), interactive_of(&header));
        let result = match self.store() {
            Ok(store) => {
                rename_preset(store, &self.authority, (&sender, interactive), &id, &name).await
            }
            Err(error) => Err(error),
        };
        result.map_err(to_fdo)
    }

    /// Deletes a saved preset, damaged or not, behind a password prompt.
    async fn delete_preset(
        &self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
        id: String,
    ) -> fdo::Result<()> {
        let _busy = Busy::new(&*self.activity);
        let (sender, interactive) = (sender_of(&header), interactive_of(&header));
        let result = match self.store() {
            Ok(store) => delete_preset(store, &self.authority, (&sender, interactive), &id).await,
            Err(error) => Err(error),
        };
        if result.is_ok()
            && let Some(keeping) = &self.keeping
        {
            keeping.deleted(&id);
        }
        self.announce(&emitter).await;
        result.map_err(to_fdo)
    }

    /// Moves the rules from `expected` to the saved preset `id` behind one password prompt that
    /// names it; `target` must be what the store holds.
    // why: the bus signature is fixed (ADR 0020), and the header and the emitter are zbus's own
    #[expect(
        clippy::too_many_arguments,
        reason = "the bus signature is fixed, and the header and the emitter are zbus's own"
    )]
    async fn apply_preset(
        &self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
        id: String,
        expected: Vec<String>,
        target: Vec<String>,
        other_inputs: u32,
        allow_lockout: bool,
    ) -> fdo::Result<(u32, u32, u32, Vec<u32>)> {
        let _busy = Busy::new(&*self.activity);
        let (sender, interactive) = (sender_of(&header), interactive_of(&header));
        let options = Options {
            other_inputs: usize::try_from(other_inputs).unwrap_or(usize::MAX),
            allow_lockout,
            through_helper: true,
        };
        let result = match (
            self.store(),
            apply::Request::parse(&expected, &target, options),
        ) {
            (Err(refused), _) | (_, Err(refused)) => Err(unchanged(refused)),
            (Ok(store), Ok(request)) => {
                apply_preset(
                    &self.reach,
                    store,
                    &self.authority,
                    (&sender, interactive),
                    &id,
                    &request,
                )
                .await
            }
        };
        if result.is_ok()
            && let Some(keeping) = &self.keeping
        {
            keeping.applied(&id);
        }
        self.announce(&emitter).await;
        result.map_err(apply_to_fdo).map(|o| outcome_on_wire(&o))
    }
}

fn outcome_on_wire(o: &Outcome) -> (u32, u32, u32, Vec<u32>) {
    (
        wire_count(o.appended),
        wire_count(o.removed),
        wire_count(o.devices_updated),
        o.devices_gone.iter().map(|d| d.0).collect(),
    )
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

    async fn may(&self, sender: &str, action: &'static str) -> Result<bool> {
        let (allowed, challenge) = self
            .check(sender, action, std::collections::HashMap::new(), false)
            .await?;
        Ok(allowed || challenge)
    }

    async fn authorizes(&self, sender: &str, details: &Details, interactive: bool) -> Result<bool> {
        let pairs = details.pairs.iter().cloned().collect();
        let (allowed, _) = self
            .check(sender, details.action, pairs, interactive)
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

    /// Starts Paused for `minutes` behind the Helper's password prompt (ADR 0025) and returns the
    /// deadline. A Helper without the method is [`Error::Incompatible`].
    fn pause(&self, minutes: u64) -> impl Future<Output = Result<u64>> {
        let _ = minutes;
        std::future::ready(Err(Error::Incompatible("no Pause".to_owned())))
    }

    /// Ends Paused now, without a prompt.
    fn end_paused(&self) -> impl Future<Output = Result<()>> {
        std::future::ready(Err(Error::Incompatible("no EndPaused".to_owned())))
    }

    /// Locked while the screen is locked, without a prompt.
    fn lock_for_screen(&self) -> impl Future<Output = Result<()>> {
        std::future::ready(Err(Error::Incompatible("no LockForScreen".to_owned())))
    }

    /// Leaves the Locked of [`Tightener::lock_for_screen`], without a prompt.
    fn unlock_for_screen(&self) -> impl Future<Output = Result<()>> {
        std::future::ready(Err(Error::Incompatible("no UnlockForScreen".to_owned())))
    }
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

    fn pause(&self, minutes: u64) -> impl Future<Output = Result<u64>> {
        pause_through(&self.conn, minutes)
    }

    fn end_paused(&self) -> impl Future<Output = Result<()>> {
        end_paused_through(&self.conn)
    }

    fn lock_for_screen(&self) -> impl Future<Output = Result<()>> {
        lock_for_screen_through(&self.conn)
    }

    fn unlock_for_screen(&self) -> impl Future<Output = Result<()>> {
        unlock_for_screen_through(&self.conn)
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

    fn apply_preset(
        &self,
        id: &str,
        expected: &[Rule],
        target: &[Rule],
        options: Options,
    ) -> impl Future<Output = std::result::Result<Outcome, ApplyError>> {
        apply_preset_through(&self.conn, id, expected, target, options)
    }
}

impl HelperClient {
    /// The connection to the system bus the helper is reached on.
    #[must_use]
    pub const fn connection(&self) -> &Connection {
        &self.conn
    }
}

/// Whether the helper is installed: its name has an owner or the system bus can activate it.
///
/// # Errors
/// The bus's own errors.
pub async fn installed(conn: &Connection) -> Result<bool> {
    let bus = crate::daemon::bus(conn).await?;
    let name = wire(zbus::names::BusName::try_from(BUS_NAME))?;
    if wire(bus.name_has_owner(name).await)? {
        return Ok(true);
    }
    let names = wire(bus.list_activatable_names().await)?;
    Ok(names.iter().any(|n| n.as_str() == BUS_NAME))
}

/// Asks the helper on `conn` to set `change`, starting it if needed, and returns the value the
/// parameter had. Never prompts.
///
/// # Errors
/// [`Error::Refused`] for a value that would loosen protection or the daemon's configured policy; [`Error::NotAuthorized`] when
/// polkit does not allow this session; [`Error::NotRunning`] when the helper is not installed or
/// the daemon is not running.
pub async fn set(conn: &Connection, change: Parameter) -> Result<Parameter> {
    let old = wire(
        proxy::helper(conn)
            .await?
            .set_parameter(change.name().name(), change.value())
            .await,
    )?;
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
    wire(proxy::helper(conn).await?.block_device(device.0).await)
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
    apply_through_helper(conn, (Apply::Rules, label), expected, target, options).await
}

/// Asks the helper on `conn` to move the rules from `expected` to the saved preset `id`, whose
/// enabled rules are `target` (ADR 0020), as [`apply_rules_through`] does.
///
/// # Errors
/// As [`apply_rules_through`].
pub async fn apply_preset_through(
    conn: &Connection,
    id: &str,
    expected: &[Rule],
    target: &[Rule],
    options: Options,
) -> std::result::Result<Outcome, ApplyError> {
    apply_through_helper(conn, (Apply::Preset, id), expected, target, options).await
}

/// Which of the Helper's two ways to apply a change.
#[derive(Clone, Copy)]
enum Apply {
    /// `ApplyRules`, whose first argument is the change's label.
    Rules,
    /// `ApplyPreset`, whose first argument is the saved preset's id.
    Preset,
}

/// `ApplyRules` or `ApplyPreset`, which take the same arguments after the method's own first one.
async fn apply_through_helper(
    conn: &Connection,
    (method, first): (Apply, &str),
    expected: &[Rule],
    target: &[Rule],
    options: Options,
) -> std::result::Result<Outcome, ApplyError> {
    let lines = |rules: &[Rule]| rules.iter().map(ToString::to_string).collect::<Vec<_>>();
    let (expected, target) = (lines(expected), lines(target));
    let other_inputs = u32::try_from(options.other_inputs).unwrap_or(u32::MAX);
    let answer = match proxy::helper(conn).await {
        Ok(helper) => wire(match method {
            Apply::Rules => {
                helper
                    .apply_rules(
                        first,
                        &expected,
                        &target,
                        other_inputs,
                        options.allow_lockout,
                    )
                    .await
            }
            Apply::Preset => {
                helper
                    .apply_preset(
                        first,
                        &expected,
                        &target,
                        other_inputs,
                        options.allow_lockout,
                    )
                    .await
            }
        }),
        Err(error) => Err(error),
    };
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
