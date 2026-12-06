//! Port rule templates (issue #21): "this port allows my mouse and blocks everything else"
//! without writing rules.
//!
//! A template is a few rules about one port, written into a preset:
//!
//! - **Block everything**: `block via-port one-of { … }`.
//! - **Only the devices I list**: an allow rule per device, as Allow always writes it
//!   ([`crate::policy::rule_for`]) and narrowed to the port, then the block rule.
//! - **Only a kind of device**: `allow with-interface match-all { … } via-port one-of { … }`, then
//!   the block rule. `match-all` takes a device only when every interface it has is of the kind,
//!   so a stick that is storage and a keyboard is not storage here.
//!
//! A port has one `via-port` name per bus (its USB 2 and USB 3 halves), so every rule names them
//! all with `one-of`. Each rule carries the label [`label`], which names the port by its
//! [`PortId`]: that is how the app finds a port's template again, replaces it when another is
//! chosen, and notices when the kernel's names for the port changed since it was written
//! ([`Applied::stale`]), which [`regenerate`] repairs.
//!
//! The rules go first in the preset, before every other rule, since the first rule that matches a
//! device decides it: a port that blocks everything must not let in a device that a later rule
//! allows anywhere. Writing them is an edit of the preset's text ([`crate::editor::Edit::Text`]),
//! so the lock-out guard runs, and applying the preset runs it again.

use crate::daemon::{Device, DeviceHandle};
use crate::editor::EditError;
use crate::policy::{Options, ViaPort, rule_for};
use crate::rule::{
    Attribute, AttributeKind, Document, InterfaceType, Line, Multi, Rule, SetOp, Target,
};

use super::PortId;

/// What every template rule's label starts with; the port's id follows.
pub const LABEL_PREFIX: &str = "usbguard-gui port ";

/// The label of a template rule for the port `id`.
#[must_use]
pub fn label(id: &PortId) -> String {
    format!("{LABEL_PREFIX}{id}")
}

/// A kind of device a port can be kept to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Keyboards, mice and every other HID device. A stick that types is one of these.
    Input,
    Storage,
    Audio,
    Camera,
    Printer,
    Network,
    SmartCard,
    Hub,
    Bluetooth,
}

impl Kind {
    pub const ALL: [Self; 9] = [
        Self::Input,
        Self::Storage,
        Self::Audio,
        Self::Camera,
        Self::Printer,
        Self::Network,
        Self::SmartCard,
        Self::Hub,
        Self::Bluetooth,
    ];

    /// A stable name for the QML, the same as [`crate::devices::Kind::key`] where they overlap.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Input => "input",
            Self::Storage => "storage",
            Self::Audio => "audio",
            Self::Camera => "camera",
            Self::Printer => "printer",
            Self::Network => "network",
            Self::SmartCard => "smartCard",
            Self::Hub => "hub",
            Self::Bluetooth => "bluetooth",
        }
    }

    #[must_use]
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.key() == key)
    }

    /// The interface classes of the kind, as `with-interface` writes them.
    #[must_use]
    pub fn interfaces(self) -> Vec<InterfaceType> {
        match self {
            Self::Input => vec![InterfaceType::Class(0x03)],
            Self::Storage => vec![InterfaceType::Class(0x08)],
            Self::Audio => vec![InterfaceType::Class(0x01)],
            Self::Camera => vec![InterfaceType::Class(0x0e)],
            Self::Printer => vec![InterfaceType::Class(0x07)],
            Self::Network => vec![InterfaceType::Class(0x02), InterfaceType::Class(0x0a)],
            Self::SmartCard => vec![InterfaceType::Class(0x0b)],
            Self::Hub => vec![InterfaceType::Class(0x09)],
            Self::Bluetooth => vec![InterfaceType::Protocol(0xe0, 0x01, 0x01)],
        }
    }

    /// Whether allowing the whole kind deserves a warning: a `BadUSB` stick looks like a keyboard.
    #[must_use]
    pub const fn warns(self) -> bool {
        matches!(self, Self::Input)
    }

    fn of(interfaces: &[InterfaceType]) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.interfaces() == interfaces)
    }
}

/// A template for one port.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Template {
    BlockAll,
    /// Only these connected devices, each matched as Allow always matches it.
    Devices(Vec<Device>),
    Kind(Kind),
}

fn via_port(via: &[String]) -> Option<Attribute> {
    let op = if via.len() == 1 {
        SetOp::Equals
    } else {
        SetOp::OneOf
    };
    Multi::new(op, via.to_vec()).map(Attribute::ViaPort)
}

fn mark(rule: &mut Rule, id: &PortId, via: &[String]) {
    rule.remove_attribute(AttributeKind::ViaPort);
    rule.remove_attribute(AttributeKind::Label);
    if let Some(port) = via_port(via) {
        // why: both were just removed, so neither is a duplicate
        let _ = rule.push_attribute(port);
    }
    let _ = rule.push_attribute(Attribute::Label(Multi::one(label(id))));
}

/// The rules of `template` for the port `id`, whose names are `via` now, in order.
#[must_use]
pub fn rules(template: &Template, id: &PortId, via: &[String]) -> Vec<Rule> {
    let mut out = Vec::new();
    match template {
        Template::BlockAll => {}
        Template::Devices(devices) => {
            for device in devices {
                let (mut rule, _) = rule_for(
                    device,
                    Options {
                        via_port: ViaPort::Never,
                    },
                );
                mark(&mut rule, id, via);
                if !out.contains(&rule) {
                    out.push(rule);
                }
            }
        }
        Template::Kind(kind) => {
            let mut rule = Rule::new(Target::Allow);
            if let Some(interfaces) = Multi::new(SetOp::MatchAll, kind.interfaces()) {
                let _ = rule.push_attribute(Attribute::WithInterface(interfaces));
            }
            mark(&mut rule, id, via);
            out.push(rule);
        }
    }
    let mut block = Rule::new(Target::Block);
    mark(&mut block, id, via);
    out.push(block);
    out
}

fn labels(rule: &Rule) -> &[String] {
    match rule.attribute(AttributeKind::Label) {
        Some(Attribute::Label(m)) => m.values(),
        _ => &[],
    }
}

fn is_for(line: &Line, id: &PortId) -> bool {
    let wanted = label(id);
    matches!(line, Line::Rule(rule) | Line::Disabled(rule) if labels(rule).contains(&wanted))
}

/// `document` with the port's template, if it has one, replaced by `rules` at the top.
#[must_use]
pub fn write(document: &Document, id: &PortId, rules: Vec<Rule>) -> Document {
    let mut lines: Vec<Line> = rules.into_iter().map(Line::Rule).collect();
    lines.extend(document.lines.iter().filter(|l| !is_for(l, id)).cloned());
    Document {
        lines,
        final_newline: true,
    }
}

/// `document` without the port's template.
#[must_use]
pub fn remove(document: &Document, id: &PortId) -> Document {
    Document {
        lines: document
            .lines
            .iter()
            .filter(|l| !is_for(l, id))
            .cloned()
            .collect(),
        final_newline: document.final_newline,
    }
}

/// `document` with the port's template rules naming the port by `via`, its names now.
#[must_use]
pub fn regenerate(document: &Document, id: &PortId, via: &[String]) -> Document {
    let mut out = document.clone();
    for line in &mut out.lines {
        if is_for(line, id)
            && let Line::Rule(rule) | Line::Disabled(rule) = line
        {
            mark(rule, id, via);
        }
    }
    out
}

/// What the template rules of a port amount to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// Everything is blocked.
    Block,
    /// Only some devices are allowed.
    Devices,
    /// Only a kind of device is allowed.
    Kind,
    /// None of these: the rules were changed by hand.
    Custom,
}

/// Which template a port has in a preset.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Applied {
    pub template: Shape,
    /// For [`Shape::Kind`], which.
    pub kind: Option<Kind>,
    /// For [`Shape::Devices`], how many it allows.
    pub devices: usize,
    /// The rules name the port by other names than it has now: the buses were numbered
    /// differently, and the template no longer matches its port until [`regenerate`]d.
    pub stale: bool,
}

/// The template the port `id`, whose names are `via` now, has in `document`; `None` for none.
#[must_use]
pub fn applied(document: &Document, id: &PortId, via: &[String]) -> Option<Applied> {
    let rules: Vec<&Rule> = document
        .lines
        .iter()
        .filter(|l| is_for(l, id))
        // a disabled template rule is not part of the template that applies
        .filter_map(|l| match l {
            Line::Rule(rule) => Some(rule),
            _ => None,
        })
        .collect();
    if rules.is_empty() {
        return None;
    }
    let mut now: Vec<&str> = via.iter().map(String::as_str).collect();
    now.sort_unstable();
    let stale = rules.iter().any(|rule| {
        let mut named: Vec<&str> = match rule.attribute(AttributeKind::ViaPort) {
            Some(Attribute::ViaPort(m)) => m.values().iter().map(String::as_str).collect(),
            _ => Vec::new(),
        };
        named.sort_unstable();
        named != now
    });
    let allows: Vec<&&Rule> = rules
        .iter()
        .filter(|r| r.target() == Target::Allow)
        .collect();
    let blocks_last = rules.last().is_some_and(|r| r.target() == Target::Block);
    let kind = match allows.as_slice() {
        [only] => match only.attribute(AttributeKind::WithInterface) {
            Some(Attribute::WithInterface(m))
                if m.op() == SetOp::MatchAll && only.attribute(AttributeKind::Id).is_none() =>
            {
                Kind::of(m.values())
            }
            _ => None,
        },
        _ => None,
    };
    let template = if !blocks_last || allows.len() + 1 != rules.len() {
        Shape::Custom
    } else if allows.is_empty() {
        Shape::Block
    } else if kind.is_some() {
        Shape::Kind
    } else {
        Shape::Devices
    };
    Some(Applied {
        template,
        kind,
        devices: if template == Shape::Devices {
            allows.len()
        } else {
            0
        },
        stale,
    })
}

/// What the user chooses for a port on the Ports page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choice {
    /// The port blocks everything.
    Block,
    /// The port takes only these devices, of the connected ones.
    Devices(Vec<DeviceHandle>),
    /// The port takes only this kind of device.
    Kind(Kind),
    /// The port's template names the port by its names now.
    Regenerate,
    /// The port has no template any more.
    Remove,
}

/// The preset's `document` after what the user chose for the port `id`, whose names are `via`
/// now; `devices` are the connected ones.
///
/// # Errors
/// [`EditError::Gone`] when none of the chosen devices is connected.
pub fn edited(
    document: &Document,
    (id, via, choice): (&PortId, &[String], &Choice),
    devices: &[Device],
) -> Result<Document, EditError> {
    let template = match choice {
        Choice::Remove => return Ok(remove(document, id)),
        Choice::Regenerate => return Ok(regenerate(document, id, via)),
        Choice::Block => Template::BlockAll,
        Choice::Devices(handles) => {
            let chosen: Vec<Device> = devices
                .iter()
                .filter(|d| handles.contains(&d.handle))
                .cloned()
                .collect();
            if chosen.is_empty() {
                return Err(EditError::Gone);
            }
            Template::Devices(chosen)
        }
        Choice::Kind(kind) => Template::Kind(*kind),
    };
    Ok(write(document, id, rules(&template, id, via)))
}
