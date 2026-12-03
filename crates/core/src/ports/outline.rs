//! The port map as the window draws it (issue #18): the computer's own sockets by the side the
//! firmware puts them on, the rest in one group, and every port as a tree, each with what is in it
//! and whether that is allowed.
//!
//! [`Outline::new`] joins a [`Map`] read from sysfs with the daemon's device list: a device is in a
//! port when its `via-port` is one of the port's names. The daemon's list decides a device's name
//! and state; a device sysfs shows and the daemon does not list (the daemon not connected, or a
//! moment between the two) is shown with sysfs's name and no state.
//!
//! - **Sides**: an external port of the computer (not on a hub) whose `physical_location` names the
//!   left, right, back or front panel, in the order [`along`] gives, or any port the user put on a
//!   side ([`super::corrections`]), at the place the user gave it.
//! - **Ports**: every other external port of the computer: no location, or a top, bottom or unknown
//!   panel.
//! - **Dock**: the ports on a hub that can be unplugged, a dock (#20).
//! - **Tree**: each controller and below it every port, internal and hidden ones included, a hub's
//!   ports under the hub's port.
//!
//! The QML reads it as JSON ([`Outline::to_json`]); every text in it is already safe to show.

use serde_json::{Value, json};

use serde::{Deserialize, Serialize};

use super::corrections::{Correction, Layout};
use super::{Horizontal, Map, Panel, Port, Vertical};
use crate::devices::Row;
use crate::text::{self, Message};

/// A side of the computer the outline draws ports on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    Left,
    Right,
    Back,
    Front,
}

impl Side {
    /// Every side, in the order the outline lists them.
    pub const ALL: [Self; 4] = [Self::Left, Self::Right, Self::Back, Self::Front];

    const fn of(panel: Panel) -> Option<Self> {
        match panel {
            Panel::Left => Some(Self::Left),
            Panel::Right => Some(Self::Right),
            Panel::Back => Some(Self::Back),
            Panel::Front => Some(Self::Front),
            Panel::Top | Panel::Bottom | Panel::Unknown => None,
        }
    }

    /// The side [`Side::key`] names.
    #[must_use]
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.key() == key)
    }

    /// A stable name for the QML: no UI text.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
            Self::Back => "back",
            Self::Front => "front",
        }
    }
}

/// Whether what is in a port is allowed, taken together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// Nothing is in it.
    Empty,
    /// Every device in it is allowed.
    Allowed,
    /// A device in it is blocked or rejected.
    Blocked,
    /// Something is in it that the daemon does not list.
    Unknown,
}

impl Status {
    /// A stable name for the QML: no UI text.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Empty => "empty",
            Self::Allowed => "allowed",
            Self::Blocked => "blocked",
            Self::Unknown => "unknown",
        }
    }
}

/// A device in a port.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plugged {
    /// The daemon's handle; `None` when only sysfs shows it.
    pub handle: Option<u32>,
    /// Its name or ID, empty when it has neither.
    pub label: String,
    /// `allowed`, `blocked` or `rejected` as [`Row::state_key`], or `unknown`.
    pub state: &'static str,
}

/// A port as the outline shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub port: Port,
    pub status: Status,
    pub devices: Vec<Plugged>,
    /// What the user changed about it, the default when nothing.
    pub correction: Correction,
    /// The side the firmware puts it on, see [`firmware_side`].
    pub firmware_side: Option<Side>,
}

impl Entry {
    /// Whether it has a `SuperSpeed` (USB 3) half.
    #[must_use]
    pub fn usb3(&self) -> bool {
        self.port.halves.iter().any(|h| h.super_speed)
    }
}

/// One line of the tree: a controller, or a port at a depth below it (1 for the computer's own).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    Controller(String),
    Port { depth: usize, entry: Entry },
}

/// The port map, grouped for drawing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outline {
    /// The ports on each side, in [`Side::ALL`]'s order, each list in [`along`]'s order.
    pub sides: Vec<(Side, Vec<Entry>)>,
    /// External ports the outline cannot place.
    pub unplaced: Vec<Entry>,
    /// Ports on a hub that can be unplugged, a dock, which the user did not put on a side.
    pub docked: Vec<Entry>,
    pub tree: Vec<Line>,
    /// How many ports the user hid.
    pub hidden: usize,
}

/// Where a port is along its side, as a sort key: top to bottom, then left to right, from how the
/// firmware describes the panel; ports it says nothing more about come last, by id.
#[must_use]
pub fn along(port: &Port) -> (u8, u8) {
    port.location.map_or((3, 3), |l| {
        let vertical = match l.vertical {
            Vertical::Upper => 0,
            Vertical::Center => 1,
            Vertical::Lower => 2,
            Vertical::Unknown => 3,
        };
        let horizontal = match l.horizontal {
            Horizontal::Left => 0,
            Horizontal::Center => 1,
            Horizontal::Right => 2,
            Horizontal::Unknown => 3,
        };
        (horizontal, vertical)
    })
}

/// The side the firmware puts a port on: an external port of the computer itself (not on a hub)
/// whose `physical_location` names the left, right, back or front panel.
#[must_use]
pub fn firmware_side(port: &Port) -> Option<Side> {
    port.location
        .filter(|_| port.parent.is_none() && port.is_external())
        .and_then(|l| Side::of(l.panel))
}

fn correction(layout: Option<&Layout>, port: &Port) -> Correction {
    layout
        .and_then(|l| l.get(&port.id))
        .cloned()
        .unwrap_or_default()
}

fn entry(port: &Port, rows: &[Row], layout: Option<&Layout>) -> Entry {
    let in_port = |via: &str| port.via_ports().any(|v| v == via);
    let mut devices: Vec<Plugged> = rows
        .iter()
        .filter(|row| in_port(&row.port))
        .map(|row| Plugged {
            handle: Some(row.handle.0),
            label: row.label().to_owned(),
            state: row.state_key(),
        })
        .collect();
    if devices.is_empty() {
        // one per half, as the daemon lists them: a hub is a USB 2 and a USB 3 device
        devices.extend(port.devices().map(|device| Plugged {
            handle: None,
            label: if device.name.is_empty() {
                format!("{:04x}:{:04x}", device.vendor, device.product)
            } else {
                device.name.clone()
            },
            state: "unknown",
        }));
    }
    let status = if devices.is_empty() {
        Status::Empty
    } else if devices
        .iter()
        .any(|d| d.state == "blocked" || d.state == "rejected")
    {
        Status::Blocked
    } else if devices.iter().all(|d| d.state == "allowed") {
        Status::Allowed
    } else {
        Status::Unknown
    };
    Entry {
        port: port.clone(),
        status,
        devices,
        correction: correction(layout, port),
        firmware_side: firmware_side(port),
    }
}

struct Inputs<'a> {
    map: &'a Map,
    rows: &'a [Row],
    layout: Option<&'a Layout>,
}

fn branch(inputs: &Inputs<'_>, port: &Port, depth: usize, tree: &mut Vec<Line>) {
    tree.push(Line::Port {
        depth,
        entry: entry(port, inputs.rows, inputs.layout),
    });
    for child in inputs.map.children(&port.id) {
        branch(inputs, child, depth + 1, tree);
    }
}

impl Outline {
    /// Groups `map`'s ports, with `layout`'s corrections, and puts `rows`, the daemon's devices, in
    /// them. A corrected side places any port, an internal one too; a hidden port is only in the tree.
    #[must_use]
    pub fn new(map: &Map, rows: &[Row], layout: Option<&Layout>) -> Self {
        let mut sides: Vec<(Side, Vec<&Port>)> =
            Side::ALL.iter().map(|s| (*s, Vec::new())).collect();
        let mut unplaced = Vec::new();
        let mut docked = Vec::new();
        let mut hidden = 0;
        for port in map.ports() {
            let fix = correction(layout, port);
            if fix.hidden {
                hidden += 1;
                continue;
            }
            let side = fix.side.or_else(|| firmware_side(port));
            match side.and_then(|s| sides.iter_mut().find(|(t, _)| *t == s)) {
                Some((_, ports)) => ports.push(port),
                None if port.behind_removable_hub => docked.push(entry(port, rows, layout)),
                None if port.is_external() => unplaced.push(entry(port, rows, layout)),
                None => {}
            }
        }
        let inputs = Inputs { map, rows, layout };
        let mut tree = Vec::new();
        let mut controller: Option<&str> = None;
        for port in map.ports().iter().filter(|p| p.parent.is_none()) {
            if controller != Some(port.controller.as_str()) {
                controller = Some(&port.controller);
                tree.push(Line::Controller(port.controller.clone()));
            }
            branch(&inputs, port, 1, &mut tree);
        }
        let place = |port: &Port| {
            let order = correction(layout, port).order.unwrap_or(u32::MAX);
            (order, along(port))
        };
        Self {
            sides: sides
                .into_iter()
                .map(|(side, mut ports)| {
                    ports.sort_by(|a, b| place(a).cmp(&place(b)).then_with(|| a.id.cmp(&b.id)));
                    (
                        side,
                        ports.into_iter().map(|p| entry(p, rows, layout)).collect(),
                    )
                })
                .collect(),
            unplaced,
            docked,
            tree,
            hidden,
        }
    }

    /// What to call the port a device named `via_port` (the daemon's `via-port`, such as `1-2`)
    /// is in: the name the user gave its socket, else `via_port` itself. `None` when no port in
    /// the map has that name, so the caller keeps what it has.
    #[must_use]
    pub fn port_name(&self, via_port: &str) -> Option<String> {
        self.tree.iter().find_map(|line| match line {
            Line::Port { entry, .. } if entry.port.via_ports().any(|v| v == via_port) => {
                let name = entry.correction.name.trim();
                Some(if name.is_empty() { via_port } else { name }.to_owned())
            }
            _ => None,
        })
    }

    /// Whether any port has a side, so the outline is worth drawing.
    #[must_use]
    pub fn placed(&self) -> bool {
        self.sides.iter().any(|(_, ports)| !ports.is_empty())
    }

    /// The outline for the QML: `{placed, hidden, sides: {left, right, back, front}, ports, dock, tree}`,
    /// each port `{id, viaPorts, usb3, external, dock, lid, status, devices: [{handle, label, state}],
    /// name, hidden, side, firmwareSide, corrected}` (handle -1 when the daemon does not list it;
    /// `side` the corrected side or "", `firmwareSide` the firmware's or ""), each tree line
    /// `{depth, controller}` for a controller (depth 0) or `{depth, port}`.
    #[must_use]
    pub fn to_json(&self) -> String {
        let sides: serde_json::Map<String, Value> = self
            .sides
            .iter()
            .map(|(side, ports)| {
                (
                    side.key().to_owned(),
                    ports.iter().map(entry_json).collect(),
                )
            })
            .collect();
        let tree: Vec<Value> = self
            .tree
            .iter()
            .map(|line| match line {
                Line::Controller(name) => json!({"depth": 0, "controller": name}),
                Line::Port { depth, entry } => json!({"depth": depth, "port": entry_json(entry)}),
            })
            .collect();
        json!({
            "placed": self.placed(),
            "sideNames": Side::ALL.map(|s| (s.key().to_owned(), Value::from(text::show(&Message::PortSide(s)).text))).into_iter().collect::<serde_json::Map<_, _>>(),
            "hidden": self.hidden,
            "sides": sides,
            "ports": self.unplaced.iter().map(entry_json).collect::<Vec<_>>(),
            "dock": self.docked.iter().map(entry_json).collect::<Vec<_>>(),
            "tree": tree,
        })
        .to_string()
    }
}

fn entry_json(entry: &Entry) -> Value {
    json!({
        "id": entry.port.id.as_str(),
        "viaPorts": entry.port.via_ports().collect::<Vec<_>>(),
        "usb3": entry.usb3(),
        "external": entry.port.is_external(),
        "dock": entry.port.behind_removable_hub,
        "lid": entry.port.location.is_some_and(|l| l.lid),
        "status": entry.status.key(),
        "statusText": text::show(&Message::PortStatus(entry.status)).text,
        "name": entry.correction.name,
        "hidden": entry.correction.hidden,
        "side": entry.correction.side.map_or("", Side::key),
        "firmwareSide": entry.firmware_side.map_or("", Side::key),
        "firmwareSideText": entry.firmware_side.map_or_else(String::new, |s| text::show(&Message::PortSide(s)).text),
        "corrected": entry.correction != Correction::default(),
        "devices": entry.devices.iter().map(|d| json!({
            "handle": d.handle.map_or(-1, i64::from),
            "label": d.label,
            "state": d.state,
            "stateText": text::show(&Message::device_state_key(d.state)).text,
        })).collect::<Vec<_>>(),
    })
}
