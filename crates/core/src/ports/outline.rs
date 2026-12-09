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
//! Every text in it is already safe to show; a frontend turns it into what its toolkit reads.

use serde::{Deserialize, Serialize};

use super::corrections::{Correction, Layout};
use super::{Horizontal, Map, Panel, Port, Vertical};
use crate::daemon::DeviceTarget;
use crate::devices::{Offer, Row};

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

    /// Whether the ports along this side run left to right (the back and the front) and not top to
    /// bottom: a move along the side is then a move left or right.
    #[must_use]
    pub const fn across(self) -> bool {
        matches!(self, Self::Back | Self::Front)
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
    /// The icon for the state of a port: an icon name of the freedesktop theme.
    #[must_use]
    pub const fn icon(self) -> &'static str {
        match self {
            Self::Empty => "drive-removable-media-usb",
            Self::Allowed => "emblem-success",
            Self::Blocked => "emblem-locked",
            Self::Unknown => "dialog-question",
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
    /// What the daemon does with it; `None` when the daemon does not list it.
    pub state: Option<DeviceTarget>,
    /// This app cannot read the daemon's description of it ([`Row::unreadable`]), so no rule can be written for
    /// it; false when the daemon does not list it.
    pub unreadable: bool,
}

impl Plugged {
    /// The icon for the state of a device in a port: an icon name of the freedesktop theme.
    #[must_use]
    pub const fn icon(&self) -> &'static str {
        match self.state {
            Some(DeviceTarget::Allow) => "emblem-success",
            Some(DeviceTarget::Block | DeviceTarget::Reject) => "emblem-locked",
            None => "dialog-question",
        }
    }

    /// What its row in a port's dialog offers, while a device request waits for its password prompt (`busy`) or
    /// not; `None` for a device the daemon does not list, which nothing can be asked for.
    #[must_use]
    pub fn offer(&self, busy: bool) -> Option<Offer> {
        self.handle
            .map(|_| Offer::of(self.state, !self.unreadable, false, busy))
    }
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

/// What is in a port, in a few words: the first device, and how many more.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Contents<'a> {
    Empty,
    /// One device, by its label, empty when it has none.
    One(&'a str),
    /// The first device's label and how many more there are.
    More {
        first: &'a str,
        others: usize,
    },
}

/// How a port is called: by the user's name, else by the kernel's names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Title<'a> {
    Named(&'a str),
    /// The kernel's names for the port (`1-1`, `1-2`), one each.
    Kernel(Vec<String>),
}

impl Entry {
    /// Whether it has a `SuperSpeed` (USB 3) half.
    #[must_use]
    pub fn usb3(&self) -> bool {
        self.port.halves.iter().any(|h| h.super_speed)
    }

    /// Whether the user changed anything about it.
    #[must_use]
    pub fn corrected(&self) -> bool {
        self.correction != Correction::default()
    }

    /// The side it is drawn on: the user's, else the firmware's; none for a port without one and
    /// for a hidden one.
    #[must_use]
    pub fn drawn_side(&self) -> Option<Side> {
        if self.correction.hidden {
            return None;
        }
        self.correction.side.or(self.firmware_side)
    }

    /// The kernel's names for the port, as a rule's via-port writes them.
    #[must_use]
    pub fn via_names(&self) -> String {
        self.port.via_ports().collect::<Vec<_>>().join(", ")
    }

    /// Whether a device the daemon lists in `device_port` is plugged into this port. "Only devices I list" ticks
    /// those at first: what is in the port now is what the user most likely means to keep it for.
    #[must_use]
    pub fn holds(&self, device_port: &str) -> bool {
        self.port.via_ports().any(|via| via == device_port)
    }

    /// What is in it, in a few words.
    #[must_use]
    pub fn contents(&self) -> Contents<'_> {
        match self.devices.as_slice() {
            [] => Contents::Empty,
            [only] => Contents::One(&only.label),
            [first, rest @ ..] => Contents::More {
                first: &first.label,
                others: rest.len(),
            },
        }
    }

    /// How it is called.
    #[must_use]
    pub fn title(&self) -> Title<'_> {
        if self.correction.name.is_empty() {
            Title::Kernel(self.port.via_ports().map(str::to_owned).collect())
        } else {
            Title::Named(&self.correction.name)
        }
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
            state: Some(row.state),
            unreadable: row.unreadable,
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
            state: None,
            unreadable: false,
        }));
    }
    let status = if devices.is_empty() {
        Status::Empty
    } else if devices
        .iter()
        .any(|d| matches!(d.state, Some(DeviceTarget::Block | DeviceTarget::Reject)))
    {
        Status::Blocked
    } else if devices.iter().all(|d| d.state == Some(DeviceTarget::Allow)) {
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
    /// Every port, in the order of the tree, the hidden ones and the internal ones too.
    pub fn entries(&self) -> impl Iterator<Item = &Entry> {
        self.tree.iter().filter_map(|line| match line {
            Line::Port { entry, .. } => Some(entry),
            Line::Controller(_) => None,
        })
    }

    /// The port with this id.
    #[must_use]
    pub fn entry(&self, id: &str) -> Option<&Entry> {
        self.entries().find(|entry| entry.port.id.as_str() == id)
    }

    /// Whether any port is corrected, so that going back to the firmware's has something to do.
    #[must_use]
    pub fn corrected(&self) -> bool {
        self.entries().any(Entry::corrected)
    }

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
}
