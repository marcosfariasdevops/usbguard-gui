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
//!   left, right, back or front panel, in the order [`along`] gives.
//! - **Ports**: every other external port: no location, a top, bottom or unknown panel, or on a hub
//!   (a dock's ports, until #20 gives them a group of their own).
//! - **Tree**: each controller and below it every port, internal ones included, a hub's ports under
//!   the hub's port.
//!
//! The QML reads it as JSON ([`Outline::to_json`]); every text in it is already safe to show.

use serde_json::{Value, json};

use super::{Horizontal, Map, Panel, Port, Vertical};
use crate::devices::Row;

/// A side of the computer the outline draws ports on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
    pub tree: Vec<Line>,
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

fn entry(port: &Port, rows: &[Row]) -> Entry {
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
    }
}

fn branch(map: &Map, rows: &[Row], port: &Port, depth: usize, tree: &mut Vec<Line>) {
    tree.push(Line::Port {
        depth,
        entry: entry(port, rows),
    });
    for child in map.children(&port.id) {
        branch(map, rows, child, depth + 1, tree);
    }
}

impl Outline {
    /// Groups `map`'s ports and puts `rows`, the daemon's devices, in them.
    #[must_use]
    pub fn new(map: &Map, rows: &[Row]) -> Self {
        let mut sides: Vec<(Side, Vec<&Port>)> =
            Side::ALL.iter().map(|s| (*s, Vec::new())).collect();
        let mut unplaced = Vec::new();
        for port in map.ports().iter().filter(|p| p.is_external()) {
            let side = port
                .location
                .filter(|_| port.parent.is_none())
                .and_then(|l| Side::of(l.panel));
            match side.and_then(|s| sides.iter_mut().find(|(t, _)| *t == s)) {
                Some((_, ports)) => ports.push(port),
                None => unplaced.push(entry(port, rows)),
            }
        }
        let mut tree = Vec::new();
        let mut controller: Option<&str> = None;
        for port in map.ports().iter().filter(|p| p.parent.is_none()) {
            if controller != Some(port.controller.as_str()) {
                controller = Some(&port.controller);
                tree.push(Line::Controller(port.controller.clone()));
            }
            branch(map, rows, port, 1, &mut tree);
        }
        Self {
            sides: sides
                .into_iter()
                .map(|(side, mut ports)| {
                    ports.sort_by(|a, b| along(a).cmp(&along(b)).then_with(|| a.id.cmp(&b.id)));
                    (side, ports.into_iter().map(|p| entry(p, rows)).collect())
                })
                .collect(),
            unplaced,
            tree,
        }
    }

    /// Whether any port has a side, so the outline is worth drawing.
    #[must_use]
    pub fn placed(&self) -> bool {
        self.sides.iter().any(|(_, ports)| !ports.is_empty())
    }

    /// The outline for the QML: `{placed, sides: {left, right, back, front}, ports, tree}`, each port
    /// `{id, viaPorts, usb3, external, dock, lid, status, devices: [{handle, label, state}]}` (handle
    /// -1 when the daemon does not list it), each tree line `{depth, controller}` for a controller
    /// (depth 0) or `{depth, port}`.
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
            "sides": sides,
            "ports": self.unplaced.iter().map(entry_json).collect::<Vec<_>>(),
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
        "devices": entry.devices.iter().map(|d| json!({
            "handle": d.handle.map_or(-1, i64::from),
            "label": d.label,
            "state": d.state,
        })).collect::<Vec<_>>(),
    })
}
