//! Typed proxies of `usbguard-dbus`'s three interfaces (ADR 0004), and the introspection the
//! compatibility check reads.
//!
//! The traits were generated from [`INTERFACE_XML`] (`usbguard1.xml`, a copy of
//! `third_party/usbguard/src/DBus/DBusInterface.xml` at the pinned upstream) by
//! `zbus-xmlgen file crates/core/src/daemon/usbguard1.xml`, then given what the XML cannot say:
//!
//! - the service and object paths;
//! - `no_autostart` on every method, Introspect included: calling `org.usbguard1` while it has no
//!   owner would start the daemon with an empty policy and block every device, the keyboard
//!   included;
//! - `allow_interactive_auth` on the four writes, and on nothing else: it is what lets polkit show
//!   its prompt since `USBGuard` 1.1.3.
//!
//! The interfaces have no properties, so building a proxy sends nothing (zbus caches no properties);
//! subscribing to a signal talks only to the bus (`AddMatch`, `GetNameOwner`), which starts
//! nothing.

use zbus::proxy;

/// The introspection data of the daemon's interfaces: what the compatibility check requires of the
/// daemon, member by member.
pub(super) const INTERFACE_XML: &str = include_str!("usbguard1.xml");

#[proxy(
    interface = "org.usbguard1",
    default_service = "org.usbguard1",
    default_path = "/org/usbguard1"
)]
pub(super) trait Root {
    #[zbus(name = "getParameter", no_autostart)]
    fn get_parameter(&self, name: &str) -> zbus::Result<String>;

    #[zbus(name = "setParameter", no_autostart, allow_interactive_auth)]
    fn set_parameter(&self, name: &str, value: &str) -> zbus::Result<String>;

    #[zbus(signal, name = "PropertyParameterChanged")]
    fn property_parameter_changed(
        &self,
        name: &str,
        value_old: &str,
        value_new: &str,
    ) -> zbus::Result<()>;

    #[zbus(signal, name = "ExceptionMessage")]
    fn exception_message(&self, context: &str, object: &str, reason: &str) -> zbus::Result<()>;
}

#[proxy(
    interface = "org.usbguard.Policy1",
    default_service = "org.usbguard1",
    default_path = "/org/usbguard1/Policy"
)]
pub(super) trait Policy {
    #[zbus(name = "listRules", no_autostart)]
    fn list_rules(&self, label: &str) -> zbus::Result<Vec<(u32, String)>>;

    #[zbus(name = "appendRule", no_autostart, allow_interactive_auth)]
    fn append_rule(&self, rule: &str, parent_id: u32, temporary: bool) -> zbus::Result<u32>;

    #[zbus(name = "removeRule", no_autostart, allow_interactive_auth)]
    fn remove_rule(&self, id: u32) -> zbus::Result<()>;
}

#[proxy(
    interface = "org.usbguard.Devices1",
    default_service = "org.usbguard1",
    default_path = "/org/usbguard1/Devices"
)]
pub(super) trait Devices {
    #[zbus(name = "listDevices", no_autostart)]
    fn list_devices(&self, query: &str) -> zbus::Result<Vec<(u32, String)>>;

    #[zbus(name = "applyDevicePolicy", no_autostart, allow_interactive_auth)]
    fn apply_device_policy(&self, id: u32, target: u32, permanent: bool) -> zbus::Result<u32>;

    #[zbus(signal, name = "DevicePresenceChanged")]
    fn device_presence_changed(
        &self,
        id: u32,
        event: u32,
        target: u32,
        device_rule: &str,
        attributes: std::collections::HashMap<&str, &str>,
    ) -> zbus::Result<()>;

    #[zbus(signal, name = "DevicePolicyChanged")]
    fn device_policy_changed(
        &self,
        id: u32,
        target_old: u32,
        target_new: u32,
        device_rule: &str,
        rule_id: u32,
        attributes: std::collections::HashMap<&str, &str>,
    ) -> zbus::Result<()>;

    #[zbus(signal, name = "DevicePolicyApplied")]
    fn device_policy_applied(
        &self,
        id: u32,
        target_new: u32,
        device_rule: &str,
        rule_id: u32,
        attributes: std::collections::HashMap<&str, &str>,
    ) -> zbus::Result<()>;
}

/// `org.freedesktop.DBus.Introspectable` on the daemon's objects. zbus's own
/// (`zbus::fdo::IntrospectableProxy`, and `zbus::Proxy::introspect` through it) would start the
/// service.
#[proxy(
    interface = "org.freedesktop.DBus.Introspectable",
    default_service = "org.usbguard1"
)]
pub(super) trait Introspectable {
    #[zbus(no_autostart)]
    fn introspect(&self) -> zbus::Result<String>;
}
