//! The computer's physical USB ports, found in sysfs (issue #17).
//!
//! The daemon knows devices, not sockets: a socket with nothing in it, which of two names
//! (`1-2`, `2-1`) are the same socket, and whether the socket is on a laptop's side or on a dock
//! are all in the kernel's `/sys/bus/usb/devices` tree. [`scan`] reads it into a [`Map`]:
//!
//! - every port of every root hub and of every hub below one, empty or not;
//! - the USB 2 and USB 3 halves of a socket as one [`Port`], joined by the kernel's `peer` link
//!   (a port with no peer stands alone with one [`Half`]);
//! - each half's [`Half::via_port`], the name the daemon gives a device in that port and a rule's
//!   `via-port` matches, and the [`Device`] in it;
//! - `connect_type` as [`ConnectType`] and, when the firmware says, `physical_location` as
//!   [`Location`] (recent kernels with ACPI only; a VM or poor firmware has none, so [`Port::location`]
//!   is `None`);
//! - which ports are on a hub ([`Port::parent`]) and whether that hub can be unplugged
//!   ([`Port::behind_removable_hub`]), so a dock's ports are told from the laptop's own.
//!
//! # The id
//!
//! [`PortId`] names a socket so that the same socket has the same id after a restart, which bus
//! numbers do not give (they follow the order the controllers were found in, which changes when a
//! Thunderbolt or USB4 controller appears late, and the USB 3 root hub can be bus 1 or bus 2). It
//! is the controller's place in the device tree, the chain of PCI slots from the root complex with
//! the bus numbers left out (`pci0000:00/02.1/00.0`), then `#` and the port chain of the socket's
//! USB 2 half (`1.3` is port 3 of the hub in port 1 of the root hub). A socket whose only half is
//! USB 3 has `+ss` after the chain. A dock's ports are named by the chain through the dock, so the
//! same dock in another socket gives its ports other ids.
//!
//! # Staying current
//!
//! The map is read from sysfs on demand and kept by the caller. [`rescan_needed`] says which
//! daemon [`Event`]s change it: the daemon reports every device that appears or goes, hubs and
//! docks included, so the app scans again then, and compares the new [`Map`] with the old one (it
//! is `PartialEq`). Nothing here uses udev or a netlink socket, so it needs nothing the Flatpak
//! lacks ([ADR 0013](../../../../docs/adr/0013-ports-from-sysfs.md)).
//!
//! Device names that come out of a device are untrusted and are made safe to show with
//! [`crate::devices::text::sanitize`].

mod corrections;
pub mod dialog;
mod outline;
mod scan;
pub mod templates;

#[cfg(test)]
mod corrections_tests;
#[cfg(test)]
mod fixture;
#[cfg(test)]
mod outline_tests;
#[cfg(test)]
mod templates_tests;
#[cfg(test)]
mod tests;

use std::fmt;

use crate::daemon::{Event, Presence};

pub use corrections::{Correction, Layout, Layouts};
pub use outline::{
    Contents, Entry, Line, Outline, Plugged, Side, Status, Title, along, firmware_side,
};
pub use scan::scan;

/// A physical socket's stable name, see the module's "The id".
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PortId(String);

impl PortId {
    /// The id as [`PortId::as_str`] gave it, such as one the QML hands back.
    #[must_use]
    pub const fn from_string(id: String) -> Self {
        Self(id)
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for PortId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// What the kernel's `connect_type` says about a port.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectType {
    /// A socket a device can be plugged into.
    Hotplug,
    /// Wired inside the computer, such as a webcam or a Bluetooth radio.
    Hardwired,
    /// The firmware says the port is not used.
    NotUsed,
    /// The firmware does not say (a VM, an external hub's ports, an older kernel).
    Unknown,
}

impl ConnectType {
    fn parse(text: &str) -> Self {
        match text {
            "hotplug" => Self::Hotplug,
            "hardwired" => Self::Hardwired,
            "not used" => Self::NotUsed,
            _ => Self::Unknown,
        }
    }

    /// Whether a user can plug into it: anything but hard-wired, an unknown type included (the
    /// glossary's "external device").
    #[must_use]
    pub const fn is_external(self) -> bool {
        !matches!(self, Self::Hardwired)
    }
}

/// Which face of the computer a port is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    Top,
    Bottom,
    Left,
    Right,
    Front,
    Back,
    Unknown,
}

impl Panel {
    fn parse(text: &str) -> Self {
        match text {
            "top" => Self::Top,
            "bottom" => Self::Bottom,
            "left" => Self::Left,
            "right" => Self::Right,
            "front" => Self::Front,
            "back" => Self::Back,
            _ => Self::Unknown,
        }
    }
}

/// Where on its panel, from the top.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Vertical {
    Upper,
    Center,
    Lower,
    Unknown,
}

impl Vertical {
    fn parse(text: &str) -> Self {
        match text {
            "upper" => Self::Upper,
            "center" => Self::Center,
            "lower" => Self::Lower,
            _ => Self::Unknown,
        }
    }
}

/// Where on its panel, from the left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Horizontal {
    Left,
    Center,
    Right,
    Unknown,
}

impl Horizontal {
    fn parse(text: &str) -> Self {
        match text {
            "left" => Self::Left,
            "center" => Self::Center,
            "right" => Self::Right,
            _ => Self::Unknown,
        }
    }
}

/// The kernel's `physical_location`: where the firmware says the socket is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Location {
    pub panel: Panel,
    pub vertical: Vertical,
    pub horizontal: Horizontal,
    /// The socket is a docking connector.
    pub dock: bool,
    /// The socket is on the lid (a screen's edge) rather than the base.
    pub lid: bool,
}

/// A device in a port, as sysfs describes it. Its name is untrusted and already made safe to show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    /// The vendor ID.
    pub vendor: u16,
    /// The product ID.
    pub product: u16,
    /// What it calls itself; empty when it says nothing.
    pub name: String,
    /// Whether it is a hub, with ports of its own.
    pub hub: bool,
}

/// One bus's view of a socket: the USB 2 half or the USB 3 half.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Half {
    /// The name a device in this half has, such as `1-2` or `1-4.3`: the daemon's `via-port`.
    /// It changes when the buses are numbered differently, [`PortId`] does not.
    pub via_port: String,
    /// Whether this is the `SuperSpeed` (USB 3) half.
    pub super_speed: bool,
    /// What is in this half now. A USB 3 device sits in one half only, a hub in both.
    pub device: Option<Device>,
}

/// A physical socket, empty or not, with its USB 2 and USB 3 halves counted as one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Port {
    pub id: PortId,
    /// The controller's place in the device tree, the first part of [`Port::id`].
    pub controller: String,
    pub connect_type: ConnectType,
    /// Where the firmware says it is; `None` when the kernel or the firmware does not say.
    pub location: Option<Location>,
    /// The USB 2 half first; one half when the port has no peer.
    pub halves: Vec<Half>,
    /// The port of the hub this port belongs to; `None` on a root hub, the computer's own.
    pub parent: Option<PortId>,
    /// Whether the hub it is on, or one above it, can be unplugged: a dock or an external hub, not
    /// a hub wired into the computer.
    pub behind_removable_hub: bool,
}

impl Port {
    /// The names a device in this port has right now, one per bus.
    pub fn via_ports(&self) -> impl Iterator<Item = &str> {
        self.halves.iter().map(|h| h.via_port.as_str())
    }

    /// What is in the port now, the hub in both halves counted once per half.
    pub fn devices(&self) -> impl Iterator<Item = &Device> {
        self.halves.iter().filter_map(|h| h.device.as_ref())
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.devices().next().is_none()
    }

    /// Whether a user can plug into it, see [`ConnectType::is_external`].
    #[must_use]
    pub const fn is_external(&self) -> bool {
        self.connect_type.is_external()
    }
}

/// Every port the kernel has, in a fixed order: by controller, then by port chain.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Map {
    ports: Vec<Port>,
}

impl Map {
    #[must_use]
    pub fn ports(&self) -> &[Port] {
        &self.ports
    }

    #[must_use]
    pub fn get(&self, id: &PortId) -> Option<&Port> {
        self.ports.iter().find(|p| &p.id == id)
    }

    /// The port a name such as `1-2`, from a device or a rule's `via-port`, belongs to.
    #[must_use]
    pub fn port_of(&self, via_port: &str) -> Option<&Port> {
        self.ports
            .iter()
            .find(|p| p.via_ports().any(|v| v == via_port))
    }

    /// The ports on the hub in `id`, the ports of a dock.
    pub fn children<'a>(&'a self, id: &'a PortId) -> impl Iterator<Item = &'a Port> {
        self.ports
            .iter()
            .filter(move |p| p.parent.as_ref() == Some(id))
    }
}

/// Whether a daemon event means the ports may have changed, so the map should be read again: a
/// device (a hub or dock among them) appeared or went, or the daemon restarted and the list starts
/// over. A device whose authorization changed did not move.
#[must_use]
pub const fn rescan_needed(event: &Event) -> bool {
    matches!(
        event,
        Event::DevicePresenceChanged {
            presence: Presence::Insert | Presence::Remove,
            ..
        } | Event::DaemonStarted
    )
}
