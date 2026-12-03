//! The D-Bus implementation of [`Daemon`]: `usbguard-dbus` on the system bus (ADR 0004).
//!
//! The calls go through the typed proxies of [`super::proxy`], generated from the daemon's
//! interface XML.
//!
//! - Nothing here starts the daemon. [`DBusDaemon::connect`] asks the bus whether `org.usbguard1`
//!   has an owner and gives up with [`Error::NotRunning`] when it has none; every call carries the
//!   `NO_AUTO_START` flag, so even a name that loses its owner between two calls is not activated
//!   (activating the service would start the daemon with an empty policy and block every device,
//!   the keyboard included).
//! - Every write carries `ALLOW_INTERACTIVE_AUTH`, which is what lets polkit show its prompt since
//!   `USBGuard` 1.1.3 (1.1.2 always lets it). Reads do not.
//! - D-Bus exposes no daemon version, so [`DBusDaemon::connect`] introspects the three objects and
//!   reports [`Error::Incompatible`] when an interface, a method or a signal of the interface XML
//!   the proxies were generated from is missing.

use std::collections::HashMap;
use std::future::Future;
use std::time::Duration;

use futures_util::StreamExt;
use zbus::fdo::DBusProxy;
use zbus::proxy::CacheProperties;
use zbus::{Connection, DBusError, Message};

use super::proxy::{DevicesProxy, INTERFACE_XML, IntrospectableProxy, PolicyProxy, RootProxy};
use super::{
    Daemon, Device, DeviceHandle, DeviceTarget, Error, Event, Events, MatchedRule, Parameter,
    ParameterName, PolicyRule, Position, Presence, Result, RuleId, RuleLine,
};
use crate::connection::Connector;
use crate::rule::{ParseError, Rule, Target, parse_rule};

const SERVICE: &str = "org.usbguard1";

/// The last rule id a client can ask for as a parent: "at the end".
const LAST_RULE: u32 = u32::MAX - 2;

/// Whether there is a daemon to talk to, as the bus tells it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Availability {
    /// `org.usbguard1` has an owner.
    Running,
    /// The service is installed (the bus can activate it) but nobody owns the name. Do not call it:
    /// that would start the daemon.
    Stopped,
    /// Neither an owner nor an activatable service: `usbguard-dbus` is not installed.
    NotInstalled,
}

/// The daemon over D-Bus.
#[derive(Clone, Debug)]
pub struct DBusDaemon {
    conn: Connection,
    /// A message bus (the system bus), as opposed to a bare peer connection, which has no name
    /// owners to ask about.
    bus: bool,
    root: RootProxy<'static>,
    policy: PolicyProxy<'static>,
    devices: DevicesProxy<'static>,
}

impl DBusDaemon {
    /// Connects to the system bus, then as [`Self::connect`].
    ///
    /// # Errors
    /// [`Error::Other`] when the system bus cannot be reached; those of [`Self::connect`].
    pub async fn connect_system() -> Result<Self> {
        let conn = Connection::system().await.map_err(|e| from_zbus(&e))?;
        Self::connect(conn).await
    }

    /// Whether `usbguard-dbus` runs, is installed but stopped, or is missing. Never starts it.
    ///
    /// # Errors
    /// The bus's own errors.
    pub async fn availability(conn: &Connection) -> Result<Availability> {
        if name_has_owner(conn).await? {
            return Ok(Availability::Running);
        }
        let activatable = bus(conn)
            .await?
            .list_activatable_names()
            .await
            .map_err(|e| from_zbus(&e.into()))?;
        Ok(if activatable.iter().any(|n| n.as_str() == SERVICE) {
            Availability::Stopped
        } else {
            Availability::NotInstalled
        })
    }

    /// Uses `conn` (a bus connection) once `org.usbguard1` has an owner and offers the three
    /// interfaces this client needs.
    ///
    /// # Errors
    /// [`Error::NotRunning`] when the name has no owner; [`Error::Incompatible`] when an
    /// interface, method or signal is missing.
    pub async fn connect(conn: Connection) -> Result<Self> {
        if !name_has_owner(&conn).await? {
            return Err(Error::NotRunning);
        }
        let daemon = Self::over(conn, true).await?;
        daemon.verify().await?;
        Ok(daemon)
    }

    /// Like [`Self::connect`] over a connection that is not to a bus, so there is no name to ask
    /// about. For the tests, which serve the interfaces on a socket pair.
    #[cfg(test)]
    pub(super) async fn connect_peer(conn: Connection) -> Result<Self> {
        let daemon = Self::over(conn, false).await?;
        daemon.verify().await?;
        Ok(daemon)
    }

    /// The client over `conn`, checking nothing. Building the proxies sends nothing.
    async fn over(conn: Connection, bus: bool) -> Result<Self> {
        Ok(Self {
            root: RootProxy::new(&conn).await.map_err(|e| from_zbus(&e))?,
            policy: PolicyProxy::new(&conn).await.map_err(|e| from_zbus(&e))?,
            devices: DevicesProxy::new(&conn).await.map_err(|e| from_zbus(&e))?,
            conn,
            bus,
        })
    }

    async fn verify(&self) -> Result<()> {
        let expected = zbus_xml::Node::from_reader(INTERFACE_XML.as_bytes())
            .map_err(|e| Error::Other(format!("the client's interface XML: {e}")))?;
        for proxy in [self.root.inner(), self.policy.inner(), self.devices.inner()] {
            let path = proxy.path().as_str();
            let interface = proxy.interface().as_str();
            let wanted = expected
                .interfaces()
                .iter()
                .find(|i| i.name().as_str() == interface)
                .ok_or_else(|| {
                    Error::Other(format!("the client's interface XML has no {interface}"))
                })?;
            let xml = IntrospectableProxy::builder(&self.conn)
                .path(path)
                .build()
                .await
                .map_err(|e| from_zbus(&e))?
                .introspect()
                .await
                .map_err(|e| match from_zbus(&e) {
                    e @ (Error::Other(_)
                    | Error::NotRunning
                    | Error::NotReady
                    | Error::NotAuthorized) => e,
                    other => Error::Incompatible(format!("{path}: {other}")),
                })?;
            verify_interface(&xml, path, wanted).map_err(Error::Incompatible)?;
        }
        Ok(())
    }
}

/// The bus itself. Calls to it start no service.
pub(crate) async fn bus(conn: &Connection) -> Result<DBusProxy<'static>> {
    DBusProxy::builder(conn)
        .cache_properties(CacheProperties::No)
        .build()
        .await
        .map_err(|e| from_zbus(&e))
}

async fn name_has_owner(conn: &Connection) -> Result<bool> {
    let service = zbus::names::BusName::try_from(SERVICE).map_err(|e| from_zbus(&e))?;
    bus(conn)
        .await?
        .name_has_owner(service)
        .await
        .map_err(|e| from_zbus(&e.into()))
}

/// A proxy call's outcome as this module's [`Result`].
pub(crate) fn wire<T, E: Into<zbus::Error>>(reply: std::result::Result<T, E>) -> Result<T> {
    reply.map_err(|e| from_zbus(&e.into()))
}

/// A call with flags the test chooses, to a method no proxy declares or with flags its proxy would
/// not send. The app's own calls all go through the typed proxies.
#[cfg(test)]
pub(crate) async fn call_on<B, R>(
    conn: &Connection,
    destination: &str,
    path: &str,
    interface: &str,
    method: &str,
    flags: zbus::proxy::MethodFlags,
    body: &B,
) -> Result<R>
where
    B: serde::Serialize + zbus::DynamicType,
    R: for<'d> zbus::wire::DynamicDeserialize<'d>,
{
    let proxy = zbus::Proxy::new(
        conn,
        destination.to_owned(),
        path.to_owned(),
        interface.to_owned(),
    )
    .await
    .map_err(|e| from_zbus(&e))?;
    match proxy
        .call_with_flags::<_, _, R>(method.to_owned(), flags, body)
        .await
    {
        Ok(Some(reply)) => Ok(reply),
        Ok(None) => Err(Error::Other(format!("{method} gave no reply"))),
        Err(e) => Err(from_zbus(&e)),
    }
}

/// Maps a D-Bus error (its name and message) to a typed [`Error`].
fn classify(name: &str, message: &str) -> Error {
    const PREFIX: &str = "org.freedesktop.DBus.Error.";
    let detail = |what: &str| {
        if message.is_empty() {
            what.to_owned()
        } else {
            format!("{what}: {message}")
        }
    };
    match name.strip_prefix(PREFIX) {
        Some("AccessDenied" | "InteractiveAuthorizationRequired") => Error::NotAuthorized,
        Some("ServiceUnknown" | "NameHasNoOwner" | "Disconnected" | "NoReply") => Error::NotRunning,
        // what usbguard-dbus answers every call with while it has no connection to the daemon
        Some("NoServer") => Error::NotReady,
        Some(
            "UnknownMethod" | "UnknownInterface" | "UnknownObject" | "UnknownProperty"
            | "InvalidArgs" | "InvalidSignature",
        ) => Error::Incompatible(detail(name)),
        Some("Failed") => Error::Refused(message.to_owned()),
        _ => Error::Other(detail(name)),
    }
}

/// The [`Error`] a failed zbus call comes to. The daemon's own text is kept in the error for the log, which is the
/// only place it is shown: the UI says it from the catalog.
pub(crate) fn from_zbus(error: &zbus::Error) -> Error {
    let typed = typed_zbus(error);
    match &typed {
        Error::Incompatible(_) | Error::Refused(_) | Error::Other(_) => {
            log::warn!("the daemon call failed: {typed}");
        }
        _ => log::debug!("the daemon call failed: {typed}"),
    }
    typed
}

fn typed_zbus(error: &zbus::Error) -> Error {
    match error {
        zbus::Error::MethodError(name, message, _) => {
            classify(name.as_str(), message.as_deref().unwrap_or_default())
        }
        zbus::Error::FDO(e) => classify(e.name().as_str(), e.description().unwrap_or_default()),
        zbus::Error::DBus(e) => classify(e.name().as_str(), e.description().unwrap_or_default()),
        _ => Error::Other(error.to_string()),
    }
}

/// Checks that the introspection `xml` of the object at `path` has every method and signal of
/// `wanted`, the interface as the client's XML describes it.
fn verify_interface(
    xml: &str,
    path: &str,
    wanted: &zbus_xml::Interface<'_>,
) -> std::result::Result<(), String> {
    let name = wanted.name();
    let node = zbus_xml::Node::from_reader(xml.as_bytes())
        .map_err(|e| format!("{path}: unreadable introspection data: {e}"))?;
    let found = node
        .interfaces()
        .iter()
        .find(|i| i.name() == name)
        .ok_or_else(|| format!("{path} has no interface {name}"))?;
    for method in wanted.methods() {
        let method = method.name();
        if !found.methods().any(|m| m.name() == method) {
            return Err(format!("{name} has no method {method}"));
        }
    }
    for signal in wanted.signals() {
        let signal = signal.name();
        if !found.signals().any(|s| s.name() == signal) {
            return Err(format!("{name} has no signal {signal}"));
        }
    }
    Ok(())
}

fn unreadable(what: &str, why: impl std::fmt::Display) -> Error {
    Error::Incompatible(format!("{what}: {why}"))
}

/// What a caller that has to understand every rule gets for one this client cannot parse.
pub(crate) fn unreadable_rule(text: &str, why: &ParseError) -> Error {
    Error::Unreadable(format!("this app cannot read the rule `{text}`: {why}"))
}

fn rule_from_wire(text: &str) -> Result<Rule> {
    parse_rule(text).map_err(|e| unreadable_rule(text, &e))
}

/// A listed device. A description that does not parse keeps the device, with the target the
/// daemon wrote first and the text (#128): the name and the serial in it are the device's own.
fn device_from_wire(handle: DeviceHandle, text: &str) -> Result<Device> {
    let known = |target: Target| {
        DeviceTarget::from_target(target)
            .ok_or_else(|| unreadable("device rule target", target.keyword()))
    };
    if let Ok(rule) = parse_rule(text) {
        return Ok(Device {
            handle,
            target: known(rule.target())?,
            rule,
            unreadable: None,
        });
    }
    let word = text.split([' ', '\t']).next().unwrap_or_default();
    let target = Target::from_keyword(word)
        .ok_or_else(|| unreadable("device rule", text))
        .and_then(known)?;
    Ok(Device::unread(handle, target, text))
}

/// The device a signal describes. The signal has the target as a number, so a description that
/// does not parse still tells which device and what was decided: it is kept as
/// [`Device::unread`], not dropped with the signal (#128).
fn device_in_signal(handle: DeviceHandle, target: DeviceTarget, text: &str) -> Device {
    match parse_rule(text) {
        Ok(rule) => Device {
            handle,
            target,
            rule,
            unreadable: None,
        },
        Err(_) => Device::unread(handle, target, text),
    }
}

fn target_from_wire(code: u32) -> Result<DeviceTarget> {
    DeviceTarget::from_code(code).ok_or_else(|| unreadable("device target", code))
}

fn parameter_from_wire(name: ParameterName, value: &str) -> Result<Parameter> {
    Parameter::parse(name, value)
        .ok_or_else(|| unreadable(&format!("value of {}", name.name()), value))
}

impl Daemon for DBusDaemon {
    async fn list_devices(&self, query: &Rule) -> Result<Vec<Device>> {
        let reply = wire(self.devices.list_devices(&query.to_string()).await)?;
        reply
            .into_iter()
            .map(|(id, text)| device_from_wire(DeviceHandle(id), &text))
            .collect()
    }

    async fn apply_device_policy(
        &self,
        device: DeviceHandle,
        target: DeviceTarget,
        permanent: bool,
    ) -> Result<Option<RuleId>> {
        let id = wire(
            self.devices
                .apply_device_policy(device.0, target.code(), permanent)
                .await,
        )?;
        Ok(match MatchedRule::from_wire(id) {
            MatchedRule::Rule(id) if permanent => Some(id),
            _ => None,
        })
    }

    async fn list_rule_lines(&self, label: Option<&str>) -> Result<Vec<RuleLine>> {
        let reply = wire(self.policy.list_rules(label.unwrap_or_default()).await)?;
        Ok(reply
            .into_iter()
            .map(|(id, text)| RuleLine {
                id: RuleId(id),
                rule: parse_rule(&text),
                text,
            })
            .collect())
    }

    async fn list_rules(&self, label: Option<&str>) -> Result<Vec<PolicyRule>> {
        let reply = wire(self.policy.list_rules(label.unwrap_or_default()).await)?;
        reply
            .into_iter()
            .map(|(id, text)| {
                Ok(PolicyRule {
                    id: RuleId(id),
                    rule: rule_from_wire(&text)?,
                })
            })
            .collect()
    }

    async fn append_rule(
        &self,
        rule: &Rule,
        position: Position,
        temporary: bool,
    ) -> Result<RuleId> {
        let parent = match position {
            Position::Last => LAST_RULE,
            Position::After(id) => id.0,
        };
        let id = wire(
            self.policy
                .append_rule(&rule.to_string(), parent, temporary)
                .await,
        )?;
        Ok(RuleId(id))
    }

    async fn remove_rule(&self, id: RuleId) -> Result<()> {
        wire(self.policy.remove_rule(id.0).await)
    }

    async fn get_parameter(&self, name: ParameterName) -> Result<Parameter> {
        let value = wire(self.root.get_parameter(name.name()).await)?;
        parameter_from_wire(name, &value)
    }

    async fn set_parameter(&self, value: Parameter) -> Result<Parameter> {
        let name = value.name();
        let previous = wire(self.root.set_parameter(name.name(), value.value()).await)?;
        parameter_from_wire(name, &previous)
    }

    async fn events(&self) -> Result<Events> {
        let mut streams: Vec<Events> = Vec::new();
        if self.bus {
            streams.push(owner_events(&self.conn).await?);
        }
        let (root, devices) = (&self.root, &self.devices);
        let signals = [
            wire(root.receive_property_parameter_changed().await)?
                .map(|s| signal_event(s.message()))
                .boxed(),
            wire(root.receive_exception_message().await)?
                .map(|s| signal_event(s.message()))
                .boxed(),
            wire(devices.receive_device_presence_changed().await)?
                .map(|s| signal_event(s.message()))
                .boxed(),
            wire(devices.receive_device_policy_changed().await)?
                .map(|s| signal_event(s.message()))
                .boxed(),
            wire(devices.receive_device_policy_applied().await)?
                .map(|s| signal_event(s.message()))
                .boxed(),
        ];
        streams.extend(signals);
        Ok(Box::pin(futures_util::stream::select_all(streams)))
    }
}

/// [`Event::DaemonStarted`] and [`Event::DaemonStopped`] as `org.usbguard1` gains and loses its owner
/// on the bus `conn`, which works before the daemon has ever run (what [`DBusDaemon::events`] cannot).
async fn owner_events(conn: &Connection) -> Result<Events> {
    let owner = wire(
        bus(conn)
            .await?
            .receive_name_owner_changed_with_args(&[(0, SERVICE)])
            .await,
    )?;
    Ok(Box::pin(owner.map(|signal| owner_event(signal.message()))))
}

/// The system bus, connected on first use so that a missing bus is an error to report and retry, not
/// a failure to start.
#[derive(Default)]
pub struct SystemBus {
    conn: futures_util::lock::Mutex<Option<Connection>>,
}

impl SystemBus {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    async fn connection(&self) -> Result<Connection> {
        let mut slot = self.conn.lock().await;
        if let Some(conn) = slot.as_ref() {
            return Ok(conn.clone());
        }
        let conn = Connection::system().await.map_err(|e| from_zbus(&e))?;
        *slot = Some(conn.clone());
        Ok(conn)
    }
}

impl Connector for SystemBus {
    type Daemon = DBusDaemon;
    type Helper = crate::protect::HelperClient;

    async fn helper(&self) -> Option<Self::Helper> {
        let conn = self.connection().await.ok()?;
        match crate::protect::installed(&conn).await {
            Ok(true) => Some(crate::protect::HelperClient::new(conn)),
            _ => None,
        }
    }

    async fn availability(&self) -> Result<Availability> {
        DBusDaemon::availability(&self.connection().await?).await
    }

    async fn connect(&self) -> Result<DBusDaemon> {
        DBusDaemon::connect(self.connection().await?).await
    }

    async fn owner_events(&self) -> Result<Events> {
        owner_events(&self.connection().await?).await
    }

    fn other_inputs(&self) -> usize {
        crate::inputs::count(std::path::Path::new("/sys"))
    }

    fn sleep(&self, time: Duration) -> impl Future<Output = ()> + Send {
        // why: the loop has no runtime of its own to ask for a timer (see the module of `Daemon`)
        let (done, wait) = futures_channel::oneshot::channel::<()>();
        std::thread::spawn(move || {
            std::thread::sleep(time);
            // the loop may have stopped waiting
            let _ = done.send(());
        });
        async move {
            let _ = wait.await;
        }
    }
}

fn owner_event(message: &Message) -> Event {
    match message.body().deserialize::<(String, String, String)>() {
        Ok((_, _, new_owner)) if new_owner.is_empty() => Event::DaemonStopped,
        Ok(_) => Event::DaemonStarted,
        Err(e) => Event::Unreadable {
            signal: "NameOwnerChanged".to_owned(),
            reason: e.to_string(),
        },
    }
}

fn signal_event(message: &Message) -> Event {
    let signal = message
        .header()
        .member()
        .map_or_default(ToString::to_string);
    decode_signal(&signal, message).unwrap_or_else(|e| Event::Unreadable {
        signal,
        reason: e.to_string(),
    })
}

type Attributes = HashMap<String, String>;

fn decode_signal(signal: &str, message: &Message) -> Result<Event> {
    let body = message.body();
    let wrong = |e: zbus::Error| unreadable("signal body", e);
    Ok(match signal {
        "PropertyParameterChanged" => {
            let (name, old, new) = body
                .deserialize::<(String, String, String)>()
                .map_err(wrong)?;
            Event::ParameterChanged { name, old, new }
        }
        "ExceptionMessage" => {
            let (context, object, reason) = body
                .deserialize::<(String, String, String)>()
                .map_err(wrong)?;
            Event::ExceptionMessage {
                context,
                object,
                reason,
            }
        }
        "DevicePresenceChanged" => {
            let (id, event, target, rule, _): (u32, u32, u32, String, Attributes) =
                body.deserialize().map_err(wrong)?;
            let target = target_from_wire(target)?;
            let described = device_in_signal(DeviceHandle(id), target, &rule);
            Event::DevicePresenceChanged {
                device: DeviceHandle(id),
                presence: Presence::from_code(event)
                    .ok_or_else(|| unreadable("presence event", event))?,
                target,
                rule: described.rule,
                unreadable: described.unreadable,
            }
        }
        "DevicePolicyChanged" => {
            let (id, old, new, rule, matched, _): (u32, u32, u32, String, u32, Attributes) =
                body.deserialize().map_err(wrong)?;
            let new = target_from_wire(new)?;
            Event::DevicePolicyChanged {
                device: DeviceHandle(id),
                old: target_from_wire(old)?,
                new,
                rule: device_in_signal(DeviceHandle(id), new, &rule).rule,
                matched: MatchedRule::from_wire(matched),
            }
        }
        "DevicePolicyApplied" => {
            let (id, target, rule, matched, _): (u32, u32, String, u32, Attributes) =
                body.deserialize().map_err(wrong)?;
            let target = target_from_wire(target)?;
            Event::DevicePolicyApplied {
                device: DeviceHandle(id),
                target,
                rule: device_in_signal(DeviceHandle(id), target, &rule).rule,
                matched: MatchedRule::from_wire(matched),
            }
        }
        other => return Err(unreadable("signal", other)),
    })
}

#[cfg(test)]
mod bus_tests;

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = r#"<node><interface name="org.usbguard.Policy1">
        <method name="listRules"/><method name="appendRule"/><method name="removeRule"/>
        </interface></node>"#;

    /// `name` as the client's interface XML describes it.
    fn wanted(name: &str) -> zbus_xml::Interface<'static> {
        let node = zbus_xml::Node::from_reader(INTERFACE_XML.as_bytes()).unwrap();
        node.interfaces()
            .iter()
            .find(|i| i.name().as_str() == name)
            .unwrap()
            .clone()
    }

    #[test]
    fn the_interface_xml_lists_what_the_client_calls() {
        let members = |name: &str| {
            let interface = wanted(name);
            let methods: Vec<String> = interface.methods().map(|m| m.name().to_string()).collect();
            let signals: Vec<String> = interface.signals().map(|s| s.name().to_string()).collect();
            (methods, signals)
        };
        assert_eq!(
            members("org.usbguard1"),
            (
                vec!["getParameter".to_owned(), "setParameter".to_owned()],
                vec![
                    "PropertyParameterChanged".to_owned(),
                    "ExceptionMessage".to_owned()
                ]
            )
        );
        assert_eq!(
            members("org.usbguard.Policy1"),
            (
                vec![
                    "listRules".to_owned(),
                    "appendRule".to_owned(),
                    "removeRule".to_owned()
                ],
                vec![]
            )
        );
        assert_eq!(
            members("org.usbguard.Devices1"),
            (
                vec!["listDevices".to_owned(), "applyDevicePolicy".to_owned()],
                vec![
                    "DevicePresenceChanged".to_owned(),
                    "DevicePolicyChanged".to_owned(),
                    "DevicePolicyApplied".to_owned()
                ]
            )
        );
    }

    #[test]
    fn complete_interface_passes() {
        let policy = wanted("org.usbguard.Policy1");
        assert_eq!(
            verify_interface(GOOD, "/org/usbguard1/Policy", &policy),
            Ok(())
        );
    }

    #[test]
    fn missing_method_signal_and_interface_are_named() {
        let policy = wanted("org.usbguard.Policy1");
        let no_remove = GOOD.replace(r#"<method name="removeRule"/>"#, "");
        assert_eq!(
            verify_interface(&no_remove, "/org/usbguard1/Policy", &policy),
            Err("org.usbguard.Policy1 has no method removeRule".to_owned())
        );
        let no_signals = r#"<node><interface name="org.usbguard.Devices1">
            <method name="listDevices"/><method name="applyDevicePolicy"/></interface></node>"#;
        assert_eq!(
            verify_interface(
                no_signals,
                "/org/usbguard1/Devices",
                &wanted("org.usbguard.Devices1")
            ),
            Err("org.usbguard.Devices1 has no signal DevicePresenceChanged".to_owned())
        );
        let root = wanted("org.usbguard1");
        assert_eq!(
            verify_interface("<node/>", "/org/usbguard1", &root),
            Err("/org/usbguard1 has no interface org.usbguard1".to_owned())
        );
        assert!(verify_interface("not xml", "/org/usbguard1", &root).is_err());
    }

    #[test]
    fn bus_and_daemon_errors_map_to_typed_errors() {
        let fdo = |n: &str| format!("org.freedesktop.DBus.Error.{n}");
        assert_eq!(
            classify(&fdo("AccessDenied"), "Not authorized."),
            Error::NotAuthorized
        );
        for gone in ["ServiceUnknown", "NameHasNoOwner", "NoReply"] {
            assert_eq!(classify(&fdo(gone), "x"), Error::NotRunning, "{gone}");
        }
        assert_eq!(
            classify(
                &fdo("NoServer"),
                "USBGuard DBus service is not connected to the daemon"
            ),
            Error::NotReady
        );
        assert!(matches!(
            classify(&fdo("UnknownMethod"), ""),
            Error::Incompatible(_)
        ));
        assert_eq!(
            classify(&fdo("Failed"), "Policy remove: rule id: id doesn't exist"),
            Error::Refused("Policy remove: rule id: id doesn't exist".to_owned())
        );
        assert!(matches!(
            classify(&fdo("AuthFailed"), "polkit"),
            Error::Other(_)
        ));
        assert!(matches!(classify("org.example.Other", ""), Error::Other(_)));
    }

    fn signal(
        interface: &str,
        member: &str,
        body: &(impl serde::Serialize + zbus::DynamicType),
    ) -> Event {
        let message = Message::signal("/org/usbguard1/Devices", interface, member)
            .build(body)
            .unwrap();
        signal_event(&message)
    }

    #[test]
    fn signals_decode_into_events() {
        let none = Attributes::new();
        let rule = "allow id 046d:c31c";
        assert_eq!(
            signal(
                "org.usbguard.Devices1",
                "DevicePolicyApplied",
                &(7_u32, 0_u32, rule, u32::MAX - 1, none.clone())
            ),
            Event::DevicePolicyApplied {
                device: DeviceHandle(7),
                target: DeviceTarget::Allow,
                rule: parse_rule(rule).unwrap(),
                matched: MatchedRule::Implicit,
            }
        );
        assert_eq!(
            signal(
                "org.usbguard.Devices1",
                "DevicePresenceChanged",
                &(7_u32, 3_u32, 1_u32, "block id 046d:c31c", none.clone())
            ),
            Event::DevicePresenceChanged {
                device: DeviceHandle(7),
                presence: Presence::Remove,
                target: DeviceTarget::Block,
                rule: parse_rule("block id 046d:c31c").unwrap(),
                unreadable: None,
            }
        );
        assert_eq!(
            signal(
                "org.usbguard.Devices1",
                "DevicePolicyChanged",
                &(7_u32, 1_u32, 0_u32, rule, 3_u32, none)
            ),
            Event::DevicePolicyChanged {
                device: DeviceHandle(7),
                old: DeviceTarget::Block,
                new: DeviceTarget::Allow,
                rule: parse_rule(rule).unwrap(),
                matched: MatchedRule::Rule(RuleId(3)),
            }
        );
        assert_eq!(
            signal(
                "org.usbguard1",
                "PropertyParameterChanged",
                &("A", "b", "c")
            ),
            Event::ParameterChanged {
                name: "A".to_owned(),
                old: "b".to_owned(),
                new: "c".to_owned()
            }
        );
    }

    #[test]
    fn a_signal_that_cannot_be_read_is_reported_not_dropped() {
        let event = signal("org.usbguard1", "ExceptionMessage", &(1_u32,));
        assert!(
            matches!(event, Event::Unreadable { ref signal, .. } if signal == "ExceptionMessage")
        );
        let event = signal(
            "org.usbguard.Devices1",
            "DevicePolicyApplied",
            &(1_u32, 9_u32, "allow", 1_u32, Attributes::new()),
        );
        assert!(matches!(event, Event::Unreadable { .. }));
    }

    #[test]
    fn a_device_signal_with_a_description_that_does_not_parse_keeps_the_device() {
        let none = Attributes::new();
        let odd = "block id 1234:5679 frobnicate 3";
        let unread = Device::unread(DeviceHandle(7), DeviceTarget::Block, odd);
        assert_eq!(
            signal(
                "org.usbguard.Devices1",
                "DevicePresenceChanged",
                &(7_u32, 1_u32, 1_u32, odd, none.clone())
            ),
            Event::DevicePresenceChanged {
                device: DeviceHandle(7),
                presence: Presence::Insert,
                target: DeviceTarget::Block,
                rule: unread.rule.clone(),
                unreadable: Some(odd.to_owned()),
            }
        );
        assert_eq!(
            signal(
                "org.usbguard.Devices1",
                "DevicePolicyChanged",
                &(7_u32, 1_u32, 0_u32, odd, 3_u32, none.clone())
            ),
            Event::DevicePolicyChanged {
                device: DeviceHandle(7),
                old: DeviceTarget::Block,
                new: DeviceTarget::Allow,
                rule: Device::unread(DeviceHandle(7), DeviceTarget::Allow, odd).rule,
                matched: MatchedRule::Rule(RuleId(3)),
            }
        );
        assert_eq!(
            signal(
                "org.usbguard.Devices1",
                "DevicePolicyApplied",
                &(7_u32, 1_u32, odd, u32::MAX - 1, none)
            ),
            Event::DevicePolicyApplied {
                device: DeviceHandle(7),
                target: DeviceTarget::Block,
                rule: unread.rule,
                matched: MatchedRule::Implicit,
            }
        );
    }
}
