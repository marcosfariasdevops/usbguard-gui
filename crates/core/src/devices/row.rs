//! A connected device as a list row, and keeping the list current.

use super::kind::Kind;
use super::text::{LIMIT, sanitize};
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
}

impl Row {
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

    /// A stable name for the state, for the QML to switch on: no UI text.
    #[must_use]
    pub const fn state_key(&self) -> &'static str {
        match self.state {
            DeviceTarget::Allow => "allowed",
            DeviceTarget::Block => "blocked",
            DeviceTarget::Reject => "rejected",
        }
    }

    /// A stable name for how wide Allow always is, likewise.
    #[must_use]
    pub const fn scope_key(&self) -> &'static str {
        match self.scope {
            Scope::ThisUnit => "thisUnit",
            Scope::ThisPort => "thisPort",
            Scope::AnyOfModel => "anyOfModel",
        }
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

/// The rows of `devices`, in the order of their handles, which does not change while the daemon runs.
#[must_use]
pub fn rows(devices: &[Device], ids: &UsbIds) -> Vec<Row> {
    let mut rows: Vec<Row> = devices.iter().map(|d| Row::new(d, ids)).collect();
    rows.sort_by_key(|r| r.handle);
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
/// then insertions and updates from the start, so each index is valid when its turn comes.
#[must_use]
pub fn diff(old: &[Row], new: &[Row]) -> Vec<Change> {
    let mut changes = Vec::new();
    let mut kept: Vec<&Row> = Vec::new();
    for (at, row) in old.iter().enumerate().rev() {
        if !new.iter().any(|n| n.handle == row.handle) {
            changes.push(Change::Remove(at));
        }
    }
    kept.extend(
        old.iter()
            .filter(|row| new.iter().any(|n| n.handle == row.handle)),
    );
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
