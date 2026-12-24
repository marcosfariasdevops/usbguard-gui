//! A connected device as a list row, and keeping the list current.

use super::kind::Kind;
use super::text::{LIMIT, maker, sanitize};
use super::usb_ids::UsbIds;
use crate::daemon::{Device, DeviceHandle, DeviceTarget, Event, Presence};
use crate::policy::{Options, Scope, ViaPort, rule_for};
use crate::rule::{Attribute, DeviceId, InterfaceType};

/// What the list shows about one device. Every text is already safe to show (see [`super::text`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub handle: DeviceHandle,
    /// The name the device reports about itself; empty when it reports none.
    pub name: String,
    /// The vendor's name from the USB ID database; empty when the database or the entry is missing.
    pub vendor: String,
    /// The product's name from the USB ID database, likewise.
    pub product: String,
    /// `vvvv:pppp`, empty when the device has no exact ID.
    pub id: String,
    /// What it is, the kind it is shown as first; never empty.
    pub kinds: Vec<Kind>,
    /// The kernel's name for the port, such as `1-2`.
    pub port: String,
    /// Allowed, blocked or rejected right now.
    pub state: DeviceTarget,
    /// How wide Allow always is for it with "only in this port" off.
    pub scope: Scope,
    /// Whether it is an input device (HID), for the lock-out guard.
    pub input: bool,
    /// This app cannot read the daemon's description of it ([`Device::unreadable`]): `name` is the
    /// daemon's text, and it can be allowed or blocked but gets no rule of ours.
    pub unreadable: bool,
    /// How it reaches the computer. [`Row::new`] can only tell from the device itself; [`rows`] also
    /// looks at the hub it is in.
    pub link: Link,
}

/// The two groups of the devices list, in the order it shows them: what needs a decision comes first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Group {
    /// Blocked or rejected: it does not work now.
    Blocked,
    /// Allowed: it works now.
    Allowed,
}

impl Group {
    #[must_use]
    pub const fn of(state: DeviceTarget) -> Self {
        match state {
            DeviceTarget::Allow => Self::Allowed,
            DeviceTarget::Block | DeviceTarget::Reject => Self::Blocked,
        }
    }

    /// How many of `rows` are in it.
    #[must_use]
    pub fn count(self, rows: &[Row]) -> usize {
        rows.iter().filter(|row| row.group() == self).count()
    }
}

/// What a device's row offers now: which of Allow, Block and Allow always take a click, whether Allow always is on
/// the row at all, and whether the row says how wide its rule would be. A row binds each answer and decides none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
// why: each flag is an answer of its own that a row binds, and they are independent
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is an answer of its own that a row binds"
)]
pub struct Offer {
    /// Allow takes a click: the device is not allowed already and no device request waits for its password prompt.
    pub allow: bool,
    /// Block takes a click: no device request waits for its password prompt.
    pub block: bool,
    /// Allow always is on the row: a rule cannot be written from a description this app cannot read.
    pub always_offered: bool,
    /// Allow always takes a click: it is offered and no device request waits for its password prompt.
    pub allow_always: bool,
    /// The row says that Allow always lets in any device of the model ([`Scope::AnyOfModel`]).
    pub any_of_model: bool,
}

impl Offer {
    /// The offer for a device in `state` (`None`: the daemon does not say), while a device request waits for its
    /// password prompt (`busy`) or not; `readable`: this app can read the daemon's description of it, and
    /// `any_of_model`: its Allow always rule would let in any device of the model.
    #[must_use]
    pub const fn of(
        state: Option<DeviceTarget>,
        readable: bool,
        any_of_model: bool,
        busy: bool,
    ) -> Self {
        Self {
            allow: !busy && !matches!(state, Some(DeviceTarget::Allow)),
            block: !busy,
            always_offered: readable,
            allow_always: !busy && readable,
            any_of_model: readable && any_of_model,
        }
    }
}

/// How a device reaches the computer (issue #206).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Link {
    /// Part of the computer: a root hub (the controller's own), or in a hard-wired port, such as an
    /// internal camera or Bluetooth radio.
    BuiltIn,
    /// In a port of the computer itself: its hub is a root hub or one wired inside the computer.
    Computer,
    /// In a port of a hub or a dock, named as the list shows it; empty when the hub is not listed
    /// and only the port's name says there is one.
    Hub(String),
    /// The daemon's description says nothing about its port.
    Unknown,
}

impl Link {
    /// The hub's name for [`Link::Hub`], else empty.
    #[must_use]
    pub fn hub(&self) -> &str {
        match self {
            Self::Hub(name) => name,
            _ => "",
        }
    }
}

/// Where a device is, from its device rule: what [`Link`] is worked out from.
#[derive(Default)]
struct Place {
    hash: String,
    parent: String,
    port: String,
    hardwired: bool,
}

impl Place {
    fn of(device: &Device) -> Self {
        let first =
            |m: &crate::rule::Multi<String>| m.values().first().cloned().unwrap_or_default();
        let mut place = Self::default();
        for attribute in device.rule.attributes() {
            match attribute {
                Attribute::Hash(m) => place.hash = first(m),
                Attribute::ParentHash(m) => place.parent = first(m),
                Attribute::ViaPort(m) => place.port = first(m),
                Attribute::WithConnectType(m) => place.hardwired = first(m) == "hardwired",
                _ => {}
            }
        }
        place
    }

    /// What the device alone says: a root hub's port is `usb<bus>`, and a port name with a `.` in
    /// its chain (`1-2.3`) is a port of a hub.
    fn link(&self) -> Link {
        if self.port.is_empty() {
            Link::Unknown
        } else if self.hardwired || self.port.starts_with("usb") {
            Link::BuiltIn
        } else if self
            .port
            .split_once('-')
            .is_some_and(|(_, chain)| chain.contains('.'))
        {
            Link::Hub(String::new())
        } else {
            Link::Computer
        }
    }
}

impl Row {
    /// The group of the list it is in, by its state.
    #[must_use]
    pub const fn group(&self) -> Group {
        Group::of(self.state)
    }

    /// The kind it is shown as: the first of `kinds`, `Other` when the list is empty.
    #[must_use]
    pub fn kind(&self) -> Kind {
        self.kinds.first().copied().unwrap_or(Kind::Other)
    }

    #[must_use]
    pub fn new(device: &Device, ids: &UsbIds) -> Self {
        let (mut name, mut id, mut port) = (String::new(), None, String::new());
        let mut interfaces: &[InterfaceType] = &[];
        for attribute in device.rule.attributes() {
            match attribute {
                Attribute::Name(m) => name = m.values().first().cloned().unwrap_or_default(),
                Attribute::ViaPort(m) => port = m.values().first().cloned().unwrap_or_default(),
                Attribute::Id(m) => {
                    if let Some(DeviceId::Exact { vendor, product }) = m.values().first() {
                        id = Some((vendor.value(), product.value()));
                    }
                }
                Attribute::WithInterface(m) => interfaces = m.values(),
                _ => {}
            }
        }
        let known = |text: Option<&str>| sanitize(text.unwrap_or_default(), LIMIT);
        let (vendor, product) = id.map_or_else(Default::default, |(v, p)| {
            (known(ids.vendor(v)), known(ids.product(v, p)))
        });
        let kinds = Kind::of_interfaces(interfaces);
        Self {
            handle: device.handle,
            // a device that cannot be read is named by what the daemon says about it
            name: sanitize(device.unreadable.as_deref().unwrap_or(&name), LIMIT),
            vendor,
            product,
            id: id.map_or_else(String::new, |(v, p)| format!("{v:04x}:{p:04x}")),
            input: interfaces.iter().any(|i| {
                matches!(
                    Kind::of_interface(*i),
                    Kind::Keyboard | Kind::Mouse | Kind::Input
                )
            }),
            kinds,
            unreadable: device.unreadable.is_some(),
            link: Place::of(device).link(),
            port: sanitize(&port, LIMIT),
            state: device.target,
            scope: rule_for(
                device,
                Options {
                    via_port: ViaPort::Never,
                },
            )
            .1,
        }
    }

    /// The device's name, else its vendor and product, else its ID: how a hub is named in the
    /// [`Link`] of a device behind it.
    fn hub_name(&self) -> String {
        if !self.name.is_empty() {
            return self.name.clone();
        }
        let maker = self.maker();
        if maker.is_empty() {
            self.id.clone()
        } else {
            maker
        }
    }

    /// Who made it and what it is, from the USB ID database: the vendor and the product, the ones that are known;
    /// empty when neither is.
    #[must_use]
    pub fn maker(&self) -> String {
        maker(&self.vendor, &self.product)
    }

    /// What the row offers, while a device request waits for its password prompt (`busy`) or not.
    #[must_use]
    pub fn offer(&self, busy: bool) -> Offer {
        Offer::of(
            Some(self.state),
            !self.unreadable,
            self.scope == Scope::AnyOfModel,
            busy,
        )
    }

    /// The device's name, or its ID, or the empty string: how to name it in a sentence.
    #[must_use]
    pub fn label(&self) -> &str {
        if self.name.is_empty() {
            &self.id
        } else {
            &self.name
        }
    }
}

/// The rows of `devices`, blocked ones first ([`Group`]), each group in the order of the handles, which does not
/// change while the daemon runs.
///
/// A device's [`Link`] is decided by its hub, the listed device whose hash is its parent hash:
/// a built-in hub (a root hub, or one wired inside the computer) puts it in a port of the computer,
/// any other names the hub. A device whose hub is not listed keeps what it says itself.
#[must_use]
pub fn rows(devices: &[Device], ids: &UsbIds) -> Vec<Row> {
    let places: Vec<Place> = devices.iter().map(Place::of).collect();
    let mut rows: Vec<Row> = devices.iter().map(|d| Row::new(d, ids)).collect();
    let links: Vec<Link> = places
        .iter()
        .zip(&rows)
        .map(|(place, row)| {
            if !matches!(row.link, Link::Computer | Link::Hub(_)) || place.parent.is_empty() {
                return row.link.clone();
            }
            let hub = places
                .iter()
                .position(|other| other.hash == place.parent && !other.hash.is_empty());
            match hub {
                Some(at) if places[at].link() == Link::BuiltIn => Link::Computer,
                Some(at) => Link::Hub(rows[at].hub_name()),
                None => row.link.clone(),
            }
        })
        .collect();
    for (row, link) in rows.iter_mut().zip(links) {
        row.link = link;
    }
    rows.sort_by_key(|r| (r.group(), r.handle));
    rows
}

/// Brings `devices` up to date with a daemon event; `true` when the list changed.
///
/// A presence signal carries the whole device rule, so it adds or replaces the device. A policy
/// signal only says the target changed, so it keeps the rule the listing gave (a signal's rule may
/// leave attributes out) and sets its target.
pub fn apply_event(devices: &mut Vec<Device>, event: &Event) -> bool {
    let before = devices.clone();
    match event {
        Event::DevicePresenceChanged {
            device,
            presence,
            target,
            rule,
            unreadable,
        } => {
            devices.retain(|d| d.handle != *device);
            if *presence != Presence::Remove {
                devices.push(Device {
                    handle: *device,
                    target: *target,
                    rule: rule.clone(),
                    unreadable: unreadable.clone(),
                });
            }
        }
        Event::DevicePolicyChanged {
            device,
            new: target,
            ..
        }
        | Event::DevicePolicyApplied { device, target, .. } => {
            if let Some(known) = devices.iter_mut().find(|d| d.handle == *device) {
                known.target = *target;
                known.rule.set_target(target.target());
                // the text starts with the target the daemon gave it then
                if let Some(text) = known.unreadable.as_mut() {
                    let rest = text.split_once([' ', '\t']).map_or("", |(_, rest)| rest);
                    *text = format!("{} {rest}", target.target().keyword());
                }
            }
        }
        _ => {}
    }
    *devices != before
}

/// One step from a list of rows towards another, applied in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// Remove the row at this index.
    Remove(usize),
    /// Insert the new list's row at this index.
    Insert(usize),
    /// Replace the row at this index with the new list's.
    Update(usize),
}

/// The changes that turn `old` into `new`, both in the order of [`rows`]: removals from the end,
/// then insertions and updates from the start, so each index is valid when its turn comes. A device whose state
/// moved it to the other [`Group`] is removed from its place and inserted in the new one.
#[must_use]
pub fn diff(old: &[Row], new: &[Row]) -> Vec<Change> {
    // within a group the order is the handles', so the rows that stay in theirs keep their order
    let stays = |row: &Row| {
        new.iter()
            .any(|n| n.handle == row.handle && n.group() == row.group())
    };
    let mut changes = Vec::new();
    for (at, row) in old.iter().enumerate().rev() {
        if !stays(row) {
            changes.push(Change::Remove(at));
        }
    }
    let kept: Vec<&Row> = old.iter().filter(|row| stays(row)).collect();
    let mut cursor = 0;
    for (at, row) in new.iter().enumerate() {
        match kept.get(cursor) {
            Some(same) if same.handle == row.handle => {
                if **same != *row {
                    changes.push(Change::Update(at));
                }
                cursor += 1;
            }
            _ => changes.push(Change::Insert(at)),
        }
    }
    changes
}
