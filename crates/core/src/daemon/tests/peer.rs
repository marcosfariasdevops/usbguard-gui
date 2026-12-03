//! `usbguard-dbus` on a socket pair, backed by a [`FakeDaemon`].
//!
//! Stricter than the daemon about the flags a call carries (ADR 0004), so every behaviour test
//! checks them on every call: a call without `NO_AUTO_START` fails (on the system bus it could start
//! the daemon), and so does a read that carries `ALLOW_INTERACTIVE_AUTH`.

use std::collections::HashMap;
use std::os::unix::net::UnixStream;

use zbus::fdo;
use zbus::message::{Flags, Header};
use zbus::object_server::SignalEmitter;
use zbus::{Connection, connection, interface};

use super::*;

/// What a call to the daemon came to, as `usbguard-dbus` answers it.
fn error(e: Error) -> fdo::Error {
    match e {
        Error::NotAuthorized => fdo::Error::AccessDenied("Not authorized.".to_owned()),
        Error::NotRunning => fdo::Error::ServiceUnknown("org.usbguard1 has no owner".to_owned()),
        Error::NotReady => {
            fdo::Error::NoServer("USBGuard DBus service is not connected to the daemon".to_owned())
        }
        Error::Incompatible(m) | Error::Refused(m) | Error::Other(m) => fdo::Error::Failed(m),
        e @ (Error::Unreadable(_) | Error::Stopped) => fdo::Error::Failed(e.to_string()),
    }
}

/// What a call is to the daemon's polkit actions.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Access {
    Read,
    Write,
}

/// Every call must carry `NO_AUTO_START`. A write must carry `ALLOW_INTERACTIVE_AUTH`: `USBGuard`
/// 1.1.3 and newer ask polkit to prompt only when the caller allows it, and with no prompt a call
/// that needs authentication is denied. A read must not carry it.
fn check_flags(header: &Header<'_>, access: Access) -> fdo::Result<()> {
    let flags = header.primary().flags();
    if !flags.contains(Flags::NO_AUTO_START) {
        return Err(fdo::Error::Failed(
            "a call without NO_AUTO_START, which could start the daemon".to_owned(),
        ));
    }
    match (access, flags.contains(Flags::ALLOW_INTERACTIVE_AUTH)) {
        (Access::Write, false) => Err(fdo::Error::AccessDenied("Not authorized.".to_owned())),
        (Access::Read, true) => Err(fdo::Error::Failed(
            "a read that asks for interactive authorization".to_owned(),
        )),
        _ => Ok(()),
    }
}

fn parse(text: &str) -> fdo::Result<Rule> {
    parse_rule(text).map_err(|e| fdo::Error::Failed(e.to_string()))
}

struct Root(FakeDaemon);

#[interface(name = "org.usbguard1")]
impl Root {
    #[zbus(name = "getParameter")]
    async fn get_parameter(
        &self,
        #[zbus(header)] header: Header<'_>,
        name: String,
    ) -> fdo::Result<String> {
        check_flags(&header, Access::Read)?;
        let name = ParameterName::from_name(&name)
            .ok_or_else(|| fdo::Error::Failed("unknown parameter".to_owned()))?;
        Ok(self
            .0
            .get_parameter(name)
            .await
            .map_err(error)?
            .value()
            .to_owned())
    }

    #[zbus(name = "setParameter")]
    async fn set_parameter(
        &self,
        #[zbus(header)] header: Header<'_>,
        name: String,
        value: String,
    ) -> fdo::Result<String> {
        check_flags(&header, Access::Write)?;
        let name = ParameterName::from_name(&name)
            .ok_or_else(|| fdo::Error::Failed("unknown parameter".to_owned()))?;
        let value = Parameter::parse(name, &value)
            .ok_or_else(|| fdo::Error::Failed("invalid value".to_owned()))?;
        Ok(self
            .0
            .set_parameter(value)
            .await
            .map_err(error)?
            .value()
            .to_owned())
    }

    // The signals are declared so introspection lists them; the tests read events from the fake.
    #[zbus(signal, name = "PropertyParameterChanged")]
    async fn property_parameter_changed(
        emitter: &SignalEmitter<'_>,
        name: &str,
        value_old: &str,
        value_new: &str,
    ) -> zbus::Result<()>;

    #[zbus(signal, name = "ExceptionMessage")]
    async fn exception_message(
        emitter: &SignalEmitter<'_>,
        context: &str,
        object: &str,
        reason: &str,
    ) -> zbus::Result<()>;
}

struct Policy(FakeDaemon);

#[interface(name = "org.usbguard.Policy1")]
impl Policy {
    #[zbus(name = "listRules")]
    async fn list_rules(
        &self,
        #[zbus(header)] header: Header<'_>,
        label: String,
    ) -> fdo::Result<Vec<(u32, String)>> {
        check_flags(&header, Access::Read)?;
        let rules = self.0.list_rule_lines(Some(&label)).await.map_err(error)?;
        Ok(rules.into_iter().map(|r| (r.id.0, r.text)).collect())
    }

    #[zbus(name = "appendRule")]
    async fn append_rule(
        &self,
        #[zbus(header)] header: Header<'_>,
        rule: String,
        parent_id: u32,
        temporary: bool,
    ) -> fdo::Result<u32> {
        check_flags(&header, Access::Write)?;
        let position = if parent_id == u32::MAX - 2 {
            Position::Last
        } else {
            Position::After(RuleId(parent_id))
        };
        let id = self
            .0
            .append_rule(&parse(&rule)?, position, temporary)
            .await;
        Ok(id.map_err(error)?.0)
    }

    #[zbus(name = "removeRule")]
    async fn remove_rule(&self, #[zbus(header)] header: Header<'_>, id: u32) -> fdo::Result<()> {
        check_flags(&header, Access::Write)?;
        self.0.remove_rule(RuleId(id)).await.map_err(error)
    }
}

struct Devices(FakeDaemon);

#[interface(name = "org.usbguard.Devices1")]
impl Devices {
    #[zbus(name = "listDevices")]
    async fn list_devices(
        &self,
        #[zbus(header)] header: Header<'_>,
        query: String,
    ) -> fdo::Result<Vec<(u32, String)>> {
        check_flags(&header, Access::Read)?;
        let devices = self.0.list_devices(&parse(&query)?).await.map_err(error)?;
        Ok(devices
            .into_iter()
            .map(|d| {
                let text = d.unreadable.unwrap_or_else(|| d.rule.to_string());
                (d.handle.0, text)
            })
            .collect())
    }

    #[zbus(name = "applyDevicePolicy")]
    async fn apply_device_policy(
        &self,
        #[zbus(header)] header: Header<'_>,
        id: u32,
        target: u32,
        permanent: bool,
    ) -> fdo::Result<u32> {
        check_flags(&header, Access::Write)?;
        let target = DeviceTarget::from_code(target)
            .ok_or_else(|| fdo::Error::Failed("invalid target".to_owned()))?;
        let rule = self
            .0
            .apply_device_policy(DeviceHandle(id), target, permanent)
            .await
            .map_err(error)?;
        Ok(rule.map_or(u32::MAX, |r| r.0))
    }

    #[zbus(signal, name = "DevicePresenceChanged")]
    async fn device_presence_changed(
        emitter: &SignalEmitter<'_>,
        id: u32,
        event: u32,
        target: u32,
        device_rule: &str,
        attributes: HashMap<String, String>,
    ) -> zbus::Result<()>;

    #[zbus(signal, name = "DevicePolicyChanged")]
    async fn device_policy_changed(
        emitter: &SignalEmitter<'_>,
        id: u32,
        target_old: u32,
        target_new: u32,
        device_rule: &str,
        rule_id: u32,
        attributes: HashMap<String, String>,
    ) -> zbus::Result<()>;

    #[zbus(signal, name = "DevicePolicyApplied")]
    async fn device_policy_applied(
        emitter: &SignalEmitter<'_>,
        id: u32,
        target_new: u32,
        device_rule: &str,
        rule_id: u32,
        attributes: HashMap<String, String>,
    ) -> zbus::Result<()>;
}

/// Serves `fake` on one end of a socket pair and returns the client end.
pub async fn serve(fake: &FakeDaemon, all: bool) -> zbus::Result<Connection> {
    let (server_end, client_end) = UnixStream::pair()?;
    let guid = zbus::Guid::generate();
    let server = connection::Builder::unix_stream(server_end)
        .server(guid)
        .p2p()
        .serve_at("/org/usbguard1", Root(fake.clone()));
    let server = if all {
        server
            .serve_at("/org/usbguard1/Policy", Policy(fake.clone()))
            .serve_at("/org/usbguard1/Devices", Devices(fake.clone()))
    } else {
        server
    };
    let client = connection::Builder::unix_stream(client_end).p2p();
    let (server, client) = futures_util::try_join!(server.build(), client.build())?;
    // The server connection serves for as long as it lives.
    std::mem::forget(server);
    Ok(client)
}

pub async fn connect(fake: &FakeDaemon) -> Result<DBusDaemon> {
    let conn = serve(fake, true)
        .await
        .map_err(|e| Error::Other(e.to_string()))?;
    DBusDaemon::connect_peer(conn).await
}

/// A service that has the root interface only.
pub async fn connect_partial(fake: &FakeDaemon) -> Result<DBusDaemon> {
    let conn = serve(fake, false)
        .await
        .map_err(|e| Error::Other(e.to_string()))?;
    DBusDaemon::connect_peer(conn).await
}
