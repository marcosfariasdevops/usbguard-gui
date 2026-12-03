//! An in-memory `usbguard-daemon` that behaves like the real one, for tests and for running the UI
//! without a daemon.
//!
//! It follows the semantics of `USBGuard` 1.1.4 that surprise (see the [module](super) documentation),
//! and a test can script it: [`FakeDaemon::plug`] and [`FakeDaemon::unplug`] move devices,
//! [`FakeDaemon::fail_next`] makes a call fail with a polkit denial or a vanished daemon,
//! [`FakeDaemon::stop`], [`FakeDaemon::start`] and [`FakeDaemon::restart`] play the daemon going away
//! ([`FakeDaemon::set_bridge_connected`] and [`FakeDaemon::restart_behind_bridge`] under a bridge that stays),
//! and a start hands out new device ids (the fake never reuses one, so a stale id is always caught;
//! the real daemon may number again from 1).
//!
//! A rule is kept as the daemon keeps it ([`Rule::as_listed`]): its attributes in the daemon's
//! order and without its comment, whatever was appended or was in the rule file.
//!
//! Simplifications: rule conditions (`if`) are not evaluated, a rejected device stays listed with
//! target `reject`, and a device's hash is whatever the test gives it.

use std::collections::VecDeque;
use std::future::{Future, ready};
use std::sync::{Arc, Mutex, MutexGuard};

use futures_channel::mpsc::{UnboundedSender, unbounded};
use futures_channel::oneshot;

use super::{
    Daemon, Device, DeviceHandle, DeviceTarget, Error, Event, Events, InsertedDevicePolicy,
    MatchedRule, Parameter, ParameterName, PolicyRule, Position, Presence, Result, RuleId,
    RuleLine,
};
use crate::rule::{Attribute, DeviceId, InterfaceType, Multi, Rule, SetOp, Target, parse_rule};

/// A call a test can make fail.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Call {
    ListDevices,
    ApplyDevicePolicy,
    ListRules,
    AppendRule,
    RemoveRule,
    GetParameter,
    SetParameter,
    Events,
}

/// How a scripted call fails.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    /// polkit says no: [`Error::NotAuthorized`].
    PolkitDenied,
    /// The daemon is gone from the bus as the call is made: [`Error::NotRunning`], and it stays
    /// gone until [`FakeDaemon::start`].
    DaemonVanished,
    /// The daemon answers with an error of its own: [`Error::Other`].
    Fails,
}

/// A USB device a test plugs in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluggedDevice {
    pub vendor: u16,
    pub product: u16,
    pub name: String,
    /// Empty: the device has none, and its device rule says `serial ""`.
    pub serial: String,
    pub hash: String,
    pub parent_hash: String,
    pub port: String,
    pub interfaces: Vec<InterfaceType>,
    pub connect_type: String,
}

impl PluggedDevice {
    /// A device with a made-up hash, parent and port, and one HID keyboard interface.
    #[must_use]
    pub fn new(vendor: u16, product: u16, name: &str) -> Self {
        Self {
            vendor,
            product,
            name: name.to_owned(),
            serial: String::new(),
            hash: format!("hash-{vendor:04x}{product:04x}"),
            parent_hash: "hash-root-hub".to_owned(),
            port: "1-1".to_owned(),
            interfaces: vec![InterfaceType::Protocol(3, 1, 1)],
            connect_type: "hotplug".to_owned(),
        }
    }
}

struct Plugged {
    handle: DeviceHandle,
    spec: PluggedDevice,
    target: DeviceTarget,
    /// What the daemon says about it after the target, when a test gave the words.
    described: Option<String>,
}

impl Plugged {
    /// `getDeviceRule(with_port=true, with_parent_hash=true)`.
    fn rule(&self, target: DeviceTarget) -> Rule {
        build_device_rule(&self.spec, target.target(), true, true)
    }

    /// The device as `listDevices` gives it.
    fn listed(&self) -> Device {
        self.listed_as(self.target)
    }

    /// The device as the daemon describes it with `target`, in a listing or a signal.
    fn listed_as(&self, target: DeviceTarget) -> Device {
        let Some(described) = &self.described else {
            return Device {
                handle: self.handle,
                target,
                rule: self.rule(target),
                unreadable: None,
            };
        };
        let text = format!("{} {described}", target.target().keyword());
        match parse_rule(&text) {
            Ok(rule) => Device {
                handle: self.handle,
                target,
                rule,
                unreadable: None,
            },
            Err(_) => Device::unread(self.handle, target, &text),
        }
    }
}

struct State {
    running: bool,
    next_device: u32,
    /// Where the next start numbers the devices from, when not on from the last handle.
    renumber: Option<u32>,
    next_rule: u32,
    rules: Vec<PolicyRule>,
    rule_file: Vec<Rule>,
    /// Lines of the rule file that this client cannot parse, listed after the rules.
    foreign: Vec<(RuleId, String)>,
    foreign_file: Vec<String>,
    saves: usize,
    devices: Vec<Plugged>,
    inserted: InsertedDevicePolicy,
    implicit: DeviceTarget,
    rules_with_port: bool,
    failures: VecDeque<(Call, Failure)>,
    /// `usbguard-dbus` has no connection to the daemon: every call answers [`Error::NotReady`].
    bridge_down: bool,
    /// How many of the next calls answer [`Error::NotReady`], as the bridge does when it has just
    /// started.
    unready: usize,
    /// The kind of call to hold back next, and the calls held back.
    hold: Option<Call>,
    held: Vec<oneshot::Sender<()>>,
    /// The signals not sent yet, while a test holds them back.
    unsent: Option<Vec<Event>>,
    /// Rules `appendRule` refuses, with the reason.
    rejected: Vec<(Rule, &'static str)>,
    subscribers: Vec<UnboundedSender<Event>>,
}

/// The fake daemon. Clones share one daemon, so a test keeps a handle to script it while the code
/// under test holds another.
#[derive(Clone)]
pub struct FakeDaemon {
    state: Arc<Mutex<State>>,
}

impl Default for FakeDaemon {
    fn default() -> Self {
        Self::new()
    }
}

impl FakeDaemon {
    /// A running daemon with an empty policy, `InsertedDevicePolicy=apply-policy`,
    /// `ImplicitPolicyTarget=block` and `DeviceRulesWithPort=false`: `USBGuard`'s defaults.
    #[must_use]
    pub fn new() -> Self {
        Self {
            state: Arc::new(Mutex::new(State {
                running: true,
                next_device: 1,
                renumber: None,
                next_rule: 1,
                rules: Vec::new(),
                rule_file: Vec::new(),
                foreign: Vec::new(),
                foreign_file: Vec::new(),
                saves: 0,
                devices: Vec::new(),
                inserted: InsertedDevicePolicy::ApplyPolicy,
                implicit: DeviceTarget::Block,
                rules_with_port: false,
                failures: VecDeque::new(),
                bridge_down: false,
                unready: 0,
                hold: None,
                held: Vec::new(),
                unsent: None,
                rejected: Vec::new(),
                subscribers: Vec::new(),
            })),
        }
    }

    /// Sets `DeviceRulesWithPort`, which only a restart changes in the real daemon.
    #[must_use]
    pub fn with_device_rules_with_port(self, on: bool) -> Self {
        self.lock().rules_with_port = on;
        self
    }

    /// Starts with these rules, as if they were in the rule file.
    #[must_use]
    pub fn with_rule_file(self, rules: Vec<Rule>) -> Self {
        {
            let mut state = self.lock();
            state.rule_file = rules;
            state.reload_rules();
        }
        self
    }

    /// Adds a line to the rule file that the rule parser rejects, as an administrator's newer
    /// syntax would be: the daemon lists it after the rules, with its text as written.
    ///
    /// # Panics
    /// When `text` is a rule this crate can parse: use [`Self::with_rule_file`].
    #[must_use]
    pub fn with_unparsed_rule(self, text: &str) -> Self {
        assert!(
            parse_rule(text).is_err(),
            "{text:?} is a rule: use with_rule_file"
        );
        {
            let mut state = self.lock();
            state.foreign_file.push(text.to_owned());
            state.reload_rules();
        }
        self
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        // why: the fake's code never panics under the lock, so it is never poisoned; if it were, the data is still plain
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Makes `appendRule` refuse `rule` with `why`, as the daemon refuses a rule it cannot use.
    pub fn reject(&self, rule: Rule, why: &'static str) {
        self.lock().rejected.push((rule, why));
    }

    /// Makes the next call of kind `call` fail.
    pub fn fail_next(&self, call: Call, failure: Failure) {
        self.lock().failures.push_back((call, failure));
    }

    /// Makes the next `calls` calls of any kind answer [`Error::NotReady`], then work: a
    /// `usbguard-dbus` that owns its name and connects to the daemon a moment later. Nobody is
    /// told when it is ready.
    pub fn not_ready_for(&self, calls: usize) {
        self.lock().unready = calls;
    }

    /// Whether `usbguard-dbus` is connected to the daemon. While it is not, every call answers
    /// [`Error::NotReady`]; nothing else changes and no event says so.
    pub fn set_bridge_connected(&self, connected: bool) {
        self.lock().bridge_down = !connected;
    }

    /// The rules the daemon would have on disk: what the last save wrote.
    #[must_use]
    pub fn rule_file(&self) -> Vec<Rule> {
        self.lock().rule_file.clone()
    }

    /// How many times the rule file was written.
    #[must_use]
    pub fn save_count(&self) -> usize {
        self.lock().saves
    }

    /// Plugs a device in. A running daemon applies its policy and announces it.
    #[must_use]
    pub fn plug(&self, device: PluggedDevice) -> DeviceHandle {
        let mut state = self.lock();
        let handle = state.new_device_handle();
        state.devices.push(Plugged {
            handle,
            spec: device,
            target: DeviceTarget::Block,
            described: None,
        });
        if state.running {
            state.on_insert(handle);
        }
        handle
    }

    /// Plugs in a device the daemon describes with `description` (what follows the target in its
    /// device rule): for the descriptions this client reads with loss (`name "\xff"`) or not at
    /// all. No rule of the policy names it, so the implicit target decides.
    #[must_use]
    pub fn plug_described(&self, description: &str) -> DeviceHandle {
        let mut state = self.lock();
        let handle = state.new_device_handle();
        let mut spec = PluggedDevice::new(0, 0, "");
        spec.hash = format!("hash-described-{handle}");
        state.devices.push(Plugged {
            handle,
            spec,
            target: DeviceTarget::Block,
            described: Some(description.to_owned()),
        });
        if state.running {
            state.on_insert(handle);
        }
        handle
    }

    /// Unplugs a device.
    pub fn unplug(&self, handle: DeviceHandle) {
        let mut state = self.lock();
        let Some(at) = state.devices.iter().position(|d| d.handle == handle) else {
            return;
        };
        let gone = state.devices.remove(at);
        if state.running {
            let last = gone.listed();
            state.emit(&Event::DevicePresenceChanged {
                device: handle,
                presence: Presence::Remove,
                target: gone.target,
                rule: last.rule,
                unreadable: last.unreadable,
            });
        }
    }

    /// The daemon goes away: calls fail with [`Error::NotRunning`] and subscribers get
    /// [`Event::DaemonStopped`].
    pub fn stop(&self) {
        let mut state = self.lock();
        state.stop();
    }

    /// The daemon comes back: the policy is read from the rule file again (temporary rules are
    /// gone, ids start over), every connected device gets a new handle and the policy is applied
    /// to it, and subscribers get [`Event::DaemonStarted`].
    pub fn start(&self) {
        let mut state = self.lock();
        if state.running {
            return;
        }
        state.running = true;
        state.boot();
        state.emit(&Event::DaemonStarted);
    }

    /// The daemon restarts under a `usbguard-dbus` that keeps running: as [`Self::restart`] for the
    /// policy and the handles, and the two parameters are the configured ones again (`USBGuard`'s
    /// defaults). `org.usbguard1` keeps its owner, so nobody is told. Use
    /// [`Self::set_bridge_connected`] for the time the daemon is away.
    pub fn restart_behind_bridge(&self) {
        let mut state = self.lock();
        state.inserted = InsertedDevicePolicy::ApplyPolicy;
        state.implicit = DeviceTarget::Block;
        state.boot();
    }

    /// Holds back the next call of kind `call`, as a write waits for its password prompt: it
    /// answers once [`Self::release`] is called. For `applyDevicePolicy` and `setParameter`.
    pub fn hold_next(&self, call: Call) {
        self.lock().hold = Some(call);
    }

    /// Lets the calls [`Self::hold_next`] held back go on.
    pub fn release(&self) {
        for held in self.lock().held.drain(..) {
            // the caller may have given up on the call
            let _ = held.send(());
        }
    }

    /// The wait of a call that is held back, when `call` is the one.
    fn held(&self, call: Call) -> Option<oneshot::Receiver<()>> {
        let mut state = self.lock();
        if state.hold != Some(call) {
            return None;
        }
        state.hold = None;
        let (release, wait) = oneshot::channel();
        state.held.push(release);
        Some(wait)
    }

    /// Keeps the signals from now on to itself until [`Self::release_signals`], as a client that
    /// has not read them yet sees it: the daemon has changed, the signal has not arrived.
    pub fn hold_signals(&self) {
        self.lock().unsent.get_or_insert_with(Vec::new);
    }

    /// Sends the signals [`Self::hold_signals`] kept, in order.
    pub fn release_signals(&self) {
        let mut state = self.lock();
        for event in state.unsent.take().unwrap_or_default() {
            state.emit(&event);
        }
    }

    /// The next start numbers the devices from `first` again, as a daemon whose handles start over:
    /// a handle a client still holds names another device then.
    pub fn number_devices_from(&self, first: DeviceHandle) {
        self.lock().renumber = Some(first.0);
    }

    /// [`Self::stop`] then [`Self::start`].
    pub fn restart(&self) {
        self.stop();
        self.start();
    }

    /// Checks the daemon is up and takes the scripted failure for `call`, if any.
    fn enter(&self, call: Call) -> Result<MutexGuard<'_, State>> {
        let mut state = self.lock();
        if !state.running {
            return Err(Error::NotRunning);
        }
        if state.bridge_down {
            return Err(Error::NotReady);
        }
        if state.unready > 0 {
            state.unready -= 1;
            return Err(Error::NotReady);
        }
        let at = state.failures.iter().position(|(c, _)| *c == call);
        if let Some((_, failure)) = at.and_then(|at| state.failures.remove(at)) {
            return Err(match failure {
                Failure::PolkitDenied => Error::NotAuthorized,
                Failure::Fails => Error::Other("the call failed".to_owned()),
                Failure::DaemonVanished => {
                    state.stop();
                    Error::NotRunning
                }
            });
        }
        Ok(state)
    }
}

fn refused<T>(why: &str) -> Result<T> {
    Err(Error::Refused(why.to_owned()))
}

impl State {
    fn new_device_handle(&mut self) -> DeviceHandle {
        let handle = DeviceHandle(self.next_device);
        self.next_device += 1;
        handle
    }

    /// What a start does: the policy from the rule file, new handles, the policy applied.
    fn boot(&mut self) {
        self.reload_rules();
        let renumbered = self
            .renumber
            .take()
            .inspect(|first| self.next_device = *first);
        let handles: Vec<DeviceHandle> = self.devices.iter().map(|d| d.handle).collect();
        for (at, old) in handles.into_iter().enumerate() {
            let new = self.new_device_handle();
            debug_assert!(renumbered.is_some() || old != new);
            self.devices[at].handle = new;
            self.devices[at].target = DeviceTarget::Block;
            let target = self.insertion_target(&self.devices[at]).0;
            self.devices[at].target = target;
        }
    }

    fn emit(&mut self, event: &Event) {
        if let Some(unsent) = self.unsent.as_mut() {
            unsent.push(event.clone());
            return;
        }
        self.subscribers
            .retain(|tx| tx.unbounded_send(event.clone()).is_ok());
    }

    fn stop(&mut self) {
        if self.running {
            self.running = false;
            self.emit(&Event::DaemonStopped);
        }
    }

    fn reload_rules(&mut self) {
        self.next_rule = 1;
        self.rules = self
            .rule_file
            .clone()
            .into_iter()
            .map(|rule| {
                let id = RuleId(self.next_rule);
                self.next_rule += 1;
                // as the daemon: it keeps a rule's parts, and lists them in its own order
                PolicyRule {
                    id,
                    rule: rule.as_listed(),
                }
            })
            .collect();
        self.foreign = self
            .foreign_file
            .clone()
            .into_iter()
            .map(|text| {
                let id = RuleId(self.next_rule);
                self.next_rule += 1;
                (id, text)
            })
            .collect();
    }

    fn save(&mut self) {
        self.rule_file = self.rules.iter().map(|r| r.rule.clone()).collect();
        self.saves += 1;
    }

    /// The rules, or only those that carry `label`.
    fn with_label(&self, label: Option<&str>) -> Vec<PolicyRule> {
        let label = label.filter(|l| !l.is_empty());
        self.rules
            .iter()
            .filter(|r| {
                label.is_none_or(|wanted| {
                    matches!(
                        r.rule.attributes().iter().find_map(|a| match a {
                            Attribute::Label(m) => Some(m),
                            _ => None,
                        }),
                        Some(m) if m.values().iter().any(|v| v == wanted)
                    )
                })
            })
            .cloned()
            .collect()
    }

    fn new_rule_id(&mut self) -> RuleId {
        let id = RuleId(self.next_rule);
        self.next_rule += 1;
        id
    }

    /// The target the policy gives an inserted device, and the rule that decided.
    fn insertion_target(&self, device: &Plugged) -> (DeviceTarget, MatchedRule) {
        match self.inserted {
            InsertedDevicePolicy::Block => (DeviceTarget::Block, MatchedRule::Implicit),
            InsertedDevicePolicy::Reject => (DeviceTarget::Reject, MatchedRule::Implicit),
            InsertedDevicePolicy::Keep => (device.target, MatchedRule::Implicit),
            InsertedDevicePolicy::ApplyPolicy => self
                .rules
                .iter()
                .find(|r| applies(&r.rule, &device.spec, false))
                .map_or((self.implicit, MatchedRule::Implicit), |r| {
                    // The daemon cannot apply `match` or `device` ("Unknown rule target"), and
                    // `processDeviceInsertion` rejects a device whose insertion throws.
                    let target =
                        DeviceTarget::from_target(r.rule.target()).unwrap_or(DeviceTarget::Reject);
                    (target, MatchedRule::Rule(r.id))
                }),
        }
    }

    fn on_insert(&mut self, handle: DeviceHandle) {
        let Some(at) = self.position(handle) else {
            return;
        };
        let new = self.devices[at].listed_as(DeviceTarget::Block);
        self.emit(&Event::DevicePresenceChanged {
            device: handle,
            presence: Presence::Insert,
            target: DeviceTarget::Block,
            rule: new.rule,
            unreadable: new.unreadable,
        });
        let (target, matched) = self.insertion_target(&self.devices[at]);
        self.set_target(at, target, matched);
    }

    /// `dmApplyDevicePolicy`: the change signal when the target changed or no rule matched, the
    /// applied signal always.
    fn set_target(&mut self, at: usize, target: DeviceTarget, matched: MatchedRule) {
        let old = self.devices[at].target;
        self.devices[at].target = target;
        let handle = self.devices[at].handle;
        let rule = self.devices[at].listed_as(target).rule;
        if old != target || matched == MatchedRule::Implicit {
            self.emit(&Event::DevicePolicyChanged {
                device: handle,
                old,
                new: target,
                rule: rule.clone(),
                matched,
            });
        }
        self.emit(&Event::DevicePolicyApplied {
            device: handle,
            target,
            rule,
            matched,
        });
    }

    fn position(&self, handle: DeviceHandle) -> Option<usize> {
        self.devices.iter().position(|d| d.handle == handle)
    }

    /// `upsertDeviceRule`: rewrites the one rule that matches the device ignoring port and
    /// parent, or appends; several matches is an error.
    fn upsert_device_rule(&mut self, at: usize, target: DeviceTarget) -> Result<RuleId> {
        let allow = target == DeviceTarget::Allow;
        let new = build_device_rule(
            &self.devices[at].spec,
            target.target(),
            allow && self.rules_with_port,
            allow,
        );
        let spec = &self.devices[at].spec;
        let matching: Vec<usize> = (0..self.rules.len())
            .filter(|&i| applies(&self.rules[i].rule, spec, true))
            .collect();
        let id = match matching[..] {
            [] => {
                let id = self.new_rule_id();
                self.rules.push(PolicyRule { id, rule: new });
                id
            }
            [i] => {
                self.rules[i].rule = new;
                self.rules[i].id
            }
            _ => return refused("Rule set upsert: rule: Cannot upsert; multiple matching rules"),
        };
        self.save();
        Ok(id)
    }
}

/// A device rule: the attributes the daemon prints, in its order (`RulePrivate::toString`).
/// `DevicePrivate::getDeviceRule` sets the serial, the name, the hash and the connect type whatever
/// their value, and an attribute that is set is printed, so a device with no serial has `serial ""`.
fn build_device_rule(
    device: &PluggedDevice,
    target: Target,
    with_port: bool,
    with_parent_hash: bool,
) -> Rule {
    let mut rule = Rule::new(target);
    let text = |s: &str| Multi::one(s.to_owned());
    // why: each attribute kind is pushed once, so a duplicate (the only error) cannot happen
    #[expect(clippy::expect_used, reason = "each attribute kind is pushed once")]
    let mut push = |attribute: Attribute| {
        rule.push_attribute(attribute)
            .expect("each attribute kind once");
    };
    push(Attribute::Id(Multi::one(DeviceId::exact(
        device.vendor,
        device.product,
    ))));
    push(Attribute::Serial(text(&device.serial)));
    push(Attribute::Name(text(&device.name)));
    push(Attribute::Hash(text(&device.hash)));
    if with_parent_hash {
        push(Attribute::ParentHash(text(&device.parent_hash)));
    }
    if with_port {
        push(Attribute::ViaPort(text(&device.port)));
    }
    if let Some(m) = Multi::new(SetOp::Equals, device.interfaces.clone()) {
        push(Attribute::WithInterface(m));
    }
    push(Attribute::WithConnectType(text(&device.connect_type)));
    rule
}

/// `rule.appliesTo(device rule)`: every attribute the rule sets must hold for the device; one it
/// leaves out matches anything. A text the device does not have is the empty string, which
/// `serial ""` matches. With `parent_insensitive` the parent hash and the port are not
/// compared.
fn applies(rule: &Rule, device: &PluggedDevice, parent_insensitive: bool) -> bool {
    let one = |s: &String| [s.clone()];
    rule.attributes().iter().all(|attribute| match attribute {
        Attribute::Id(m) => set_applies(
            m,
            &[DeviceId::exact(device.vendor, device.product)],
            |l, r| match (l, r) {
                (DeviceId::Any, _) => true,
                (DeviceId::Vendor(v), DeviceId::Exact { vendor, .. }) => v == vendor,
                (l, r) => l == r,
            },
        ),
        Attribute::Name(m) => set_applies(m, &one(&device.name), |l, r| l == r),
        Attribute::Serial(m) => set_applies(m, &one(&device.serial), |l, r| l == r),
        Attribute::Hash(m) => set_applies(m, &one(&device.hash), |l, r| l == r),
        Attribute::ParentHash(m) => {
            parent_insensitive || set_applies(m, &one(&device.parent_hash), |l, r| l == r)
        }
        Attribute::ViaPort(m) => {
            parent_insensitive || set_applies(m, &one(&device.port), |l, r| l == r)
        }
        Attribute::WithConnectType(m) => set_applies(m, &one(&device.connect_type), |l, r| l == r),
        Attribute::WithInterface(m) => {
            set_applies(m, &device.interfaces, |l, r| interface_matches(*l, *r))
        }
        Attribute::Label(_) | Attribute::If(_) => true,
    })
}

fn interface_matches(rule: InterfaceType, device: InterfaceType) -> bool {
    let parts = |i: InterfaceType| match i {
        InterfaceType::Class(c) => (c, None, None),
        InterfaceType::Subclass(c, s) => (c, Some(s), None),
        InterfaceType::Protocol(c, s, p) => (c, Some(s), Some(p)),
    };
    let (rc, rs, rp) = parts(rule);
    let (dc, ds, dp) = parts(device);
    rc == dc && (rs.is_none() || rs == ds) && (rp.is_none() || rp == dp)
}

/// The set operators of the rule language, with the rule's values on the left.
fn set_applies<T>(rule: &Multi<T>, device: &[T], matches: impl Fn(&T, &T) -> bool) -> bool {
    let values = rule.values();
    let any = |l: &T| device.iter().any(|r| matches(l, r));
    match rule.op() {
        SetOp::AllOf => values.iter().all(any),
        SetOp::OneOf => values.iter().any(any),
        SetOp::NoneOf => !values.iter().any(any),
        SetOp::Equals => {
            values.iter().all(any) && device.iter().all(|r| values.iter().any(|l| matches(l, r)))
        }
        SetOp::EqualsOrdered => {
            values.len() == device.len() && values.iter().zip(device).all(|(l, r)| matches(l, r))
        }
        SetOp::MatchAll => true,
    }
}

impl Daemon for FakeDaemon {
    fn list_devices(&self, query: &Rule) -> impl Future<Output = Result<Vec<Device>>> + Send {
        ready((|| {
            let state = self.enter(Call::ListDevices)?;
            let wanted = match query.target() {
                Target::Match | Target::Device => None,
                Target::Allow => Some(DeviceTarget::Allow),
                Target::Block => Some(DeviceTarget::Block),
                Target::Reject => return refused("invalid device query target"),
            };
            Ok(state
                .devices
                .iter()
                .filter(|d| wanted.is_none_or(|t| t == d.target))
                .filter(|d| applies(query, &d.spec, false))
                .map(Plugged::listed)
                .collect())
        })())
    }

    fn apply_device_policy(
        &self,
        device: DeviceHandle,
        target: DeviceTarget,
        permanent: bool,
    ) -> impl Future<Output = Result<Option<RuleId>>> + Send {
        let (this, held) = (self.clone(), self.held(Call::ApplyDevicePolicy));
        async move {
            if let Some(held) = held {
                let _ = held.await;
            }
            let mut state = this.enter(Call::ApplyDevicePolicy)?;
            let Some(at) = state.position(device) else {
                return refused("device id doesn't exist");
            };
            let rule = if permanent {
                Some(state.upsert_device_rule(at, target)?)
            } else {
                None
            };
            state.set_target(
                at,
                target,
                rule.map_or(MatchedRule::None, MatchedRule::Rule),
            );
            Ok(rule)
        }
    }

    fn list_rules(
        &self,
        label: Option<&str>,
    ) -> impl Future<Output = Result<Vec<PolicyRule>>> + Send {
        ready((|| {
            let state = self.enter(Call::ListRules)?;
            // as the D-Bus client: this listing hands out rules, so it cannot hold a line that is not one
            if label.is_none_or(str::is_empty)
                && let Some(error) = state.foreign.iter().find_map(|(_, text)| {
                    parse_rule(text)
                        .err()
                        .map(|why| super::unreadable_rule(text, &why))
                })
            {
                return Err(error);
            }
            Ok(state.with_label(label))
        })())
    }

    fn list_rule_lines(
        &self,
        label: Option<&str>,
    ) -> impl Future<Output = Result<Vec<RuleLine>>> + Send {
        ready((|| {
            let state = self.enter(Call::ListRules)?;
            let mut lines: Vec<RuleLine> = state
                .with_label(label)
                .into_iter()
                .map(|r| RuleLine {
                    id: r.id,
                    text: r.rule.to_string(),
                    rule: Ok(r.rule),
                })
                .collect();
            // a label filter only matches rules that name it, which an unparsed line cannot be known to
            if label.is_none_or(str::is_empty) {
                lines.extend(state.foreign.iter().map(|(id, text)| RuleLine {
                    id: *id,
                    text: text.clone(),
                    rule: parse_rule(text),
                }));
            }
            Ok(lines)
        })())
    }

    fn append_rule(
        &self,
        rule: &Rule,
        position: Position,
        temporary: bool,
    ) -> impl Future<Output = Result<RuleId>> + Send {
        ready((|| {
            let mut state = self.enter(Call::AppendRule)?;
            if let Some((_, why)) = state.rejected.iter().find(|(r, _)| r == rule) {
                return refused(why);
            }
            let at = match position {
                Position::Last => state.rules.len(),
                Position::After(parent) => match state.rules.iter().position(|r| r.id == parent) {
                    Some(i) => i + 1,
                    None => return refused("Policy append: rule: Invalid parent ID"),
                },
            };
            let id = state.new_rule_id();
            state.rules.insert(
                at,
                PolicyRule {
                    id,
                    rule: rule.as_listed(),
                },
            );
            if !temporary {
                state.save();
            }
            Ok(id)
        })())
    }

    fn remove_rule(&self, id: RuleId) -> impl Future<Output = Result<()>> + Send {
        ready((|| {
            let mut state = self.enter(Call::RemoveRule)?;
            if let Some(at) = state.foreign.iter().position(|(f, _)| *f == id) {
                state.foreign.remove(at);
                state.foreign_file.remove(at);
                state.saves += 1;
                return Ok(());
            }
            let Some(at) = state.rules.iter().position(|r| r.id == id) else {
                return refused("Policy remove: rule id: id doesn't exist");
            };
            state.rules.remove(at);
            state.save();
            Ok(())
        })())
    }

    fn get_parameter(&self, name: ParameterName) -> impl Future<Output = Result<Parameter>> + Send {
        ready((|| {
            let state = self.enter(Call::GetParameter)?;
            Ok(match name {
                ParameterName::InsertedDevicePolicy => {
                    Parameter::InsertedDevicePolicy(state.inserted)
                }
                ParameterName::ImplicitPolicyTarget => {
                    Parameter::ImplicitPolicyTarget(state.implicit)
                }
            })
        })())
    }

    fn set_parameter(&self, value: Parameter) -> impl Future<Output = Result<Parameter>> + Send {
        let (this, held) = (self.clone(), self.held(Call::SetParameter));
        async move {
            if let Some(held) = held {
                let _ = held.await;
            }
            let mut state = this.enter(Call::SetParameter)?;
            let previous = match value {
                Parameter::InsertedDevicePolicy(p) => {
                    Parameter::InsertedDevicePolicy(std::mem::replace(&mut state.inserted, p))
                }
                Parameter::ImplicitPolicyTarget(t) => {
                    Parameter::ImplicitPolicyTarget(std::mem::replace(&mut state.implicit, t))
                }
            };
            state.emit(&Event::ParameterChanged {
                name: value.name().name().to_owned(),
                old: previous.value().to_owned(),
                new: value.value().to_owned(),
            });
            Ok(previous)
        }
    }

    fn events(&self) -> impl Future<Output = Result<Events>> + Send {
        ready((|| {
            let mut state = self.enter(Call::Events)?;
            let (tx, rx) = unbounded();
            state.subscribers.push(tx);
            Ok(Box::pin(rx) as Events)
        })())
    }
}
