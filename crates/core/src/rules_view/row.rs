//! A listed rule as a row of the rules page, and the changes between two listings.

use crate::daemon::{Error, RuleId, RuleLine};
use crate::devices::text::{LIMIT, maker, sanitize};
use crate::devices::{Change, Kind, UsbIds};
use crate::rule::{Attribute, DeviceId, Rule, Target};

/// The longest a rule's own text is shown. A rule is one line the user may want to read whole, so
/// this is far above [`LIMIT`].
pub const TEXT_LIMIT: usize = 1000;

/// How many devices a rule is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    /// The rule could not be read, so nothing is known.
    Unknown,
    /// No attribute narrows it: it matches every device.
    EveryDevice,
    /// It names a serial number: one unit of a model.
    ThisUnit,
    /// It names a vendor and product and no serial number: any device of that model.
    /// A hash without a serial reads as this too: it is the same for every unit of the model.
    AnyOfModel,
    /// Something else narrows it: a vendor alone, a name, an interface, a port.
    Narrowed,
    /// Its ID has an upper-case digit, which no device's ID has: `USBGuard` compares IDs as text,
    /// so the rule matches no device ([`crate::guard::id_fits_no_device`]).
    NoDevice,
}

impl Reach {
    /// A stable name for the QML to switch on: no UI text.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::EveryDevice => "everyDevice",
            Self::ThisUnit => "thisUnit",
            Self::AnyOfModel => "anyOfModel",
            Self::Narrowed => "narrowed",
            Self::NoDevice => "noDevice",
        }
    }
}

/// What the page shows about one rule. Every text is already safe to show (see
/// [`crate::devices::text`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub id: RuleId,
    /// The rule as the daemon wrote it, to show on demand.
    pub text: String,
    /// The same, untouched: what a [`super::Removal`] must name. Never shown.
    pub raw: String,
    /// `None` for a rule that could not be read.
    pub target: Option<Target>,
    /// The device name the rule names; empty when it names none.
    pub name: String,
    /// The vendor's name from the USB ID database; empty when unknown.
    pub vendor: String,
    /// The product's name from the USB ID database; empty when unknown.
    pub product: String,
    /// `vvvv:pppp`, or `vvvv:*` for a vendor alone, as the rule writes it; empty when the rule has
    /// no ID.
    pub device_id: String,
    pub reach: Reach,
    /// The ports the rule names (the kernel's names, such as `1-2`), separated by commas.
    pub port: String,
    /// What the interfaces it names are, each kind once; empty when it names none.
    pub kinds: Vec<Kind>,
    /// It only applies while a condition holds (an `if` clause).
    pub conditional: bool,
    /// The trailing `# comment` of the rule.
    pub comment: String,
    /// Why the rule could not be read, in the parser's words; empty when it could.
    pub problem: String,
}

impl Row {
    #[must_use]
    pub fn new(line: &RuleLine, ids: &UsbIds) -> Self {
        let mut row = Self {
            id: line.id,
            text: sanitize(&line.text, TEXT_LIMIT),
            raw: line.text.clone(),
            target: None,
            name: String::new(),
            vendor: String::new(),
            product: String::new(),
            device_id: String::new(),
            reach: Reach::Unknown,
            port: String::new(),
            kinds: Vec::new(),
            conditional: false,
            comment: String::new(),
            problem: String::new(),
        };
        match &line.rule {
            Ok(rule) => row.describe(rule, ids),
            Err(error) => row.problem = sanitize(&error.to_string(), TEXT_LIMIT),
        }
        row
    }

    fn describe(&mut self, rule: &Rule, ids: &UsbIds) {
        self.target = Some(rule.target());
        self.comment = sanitize(rule.comment().unwrap_or_default(), LIMIT);
        let mut exact = None;
        let mut named_a_unit = false;
        let mut narrowed = false;
        for attribute in rule.attributes() {
            match attribute {
                Attribute::Name(m) => {
                    self.name = sanitize(m.values().first().map_or("", String::as_str), LIMIT);
                    narrowed = true;
                }
                Attribute::Id(m) => match m.values().first() {
                    Some(DeviceId::Exact { vendor, product }) => {
                        exact = Some((vendor.value(), product.value()));
                        self.device_id = format!("{vendor}:{product}");
                    }
                    Some(DeviceId::Vendor(vendor)) => {
                        self.device_id = format!("{vendor}:*");
                        narrowed = true;
                    }
                    Some(DeviceId::Any) | None => {}
                },
                // the daemon writes `serial ""` for a device that has none: that names no unit, and
                // still leaves out the devices that have a serial
                Attribute::Serial(_) => {
                    if crate::policy::has_serial(rule) {
                        named_a_unit = true;
                    } else {
                        narrowed = true;
                    }
                }
                Attribute::ViaPort(m) => {
                    self.port = sanitize(&m.values().join(", "), LIMIT);
                    narrowed = true;
                }
                Attribute::WithInterface(m) => {
                    self.kinds = Kind::of_interfaces(m.values());
                    narrowed = true;
                }
                // a hash is the same for every unit of a model that has no serial: it names no unit
                Attribute::Hash(_) | Attribute::ParentHash(_) | Attribute::WithConnectType(_) => {
                    narrowed = true;
                }
                Attribute::If(_) => self.conditional = true,
                Attribute::Label(_) => {}
            }
        }
        if let Some((vendor, product)) = exact {
            let known = |text: Option<&str>| sanitize(text.unwrap_or_default(), LIMIT);
            self.vendor = known(ids.vendor(vendor));
            self.product = known(ids.product(vendor, product));
        }
        self.reach = if crate::guard::id_fits_no_device(rule) {
            Reach::NoDevice
        } else if named_a_unit {
            Reach::ThisUnit
        } else if exact.is_some() {
            Reach::AnyOfModel
        } else if narrowed {
            Reach::Narrowed
        } else {
            Reach::EveryDevice
        };
    }

    /// A stable name for the target, for the QML to switch on: `unreadable` for a rule that could not
    /// be read.
    #[must_use]
    pub const fn target_key(&self) -> &'static str {
        match self.target {
            Some(target) => match target {
                Target::Allow => "allow",
                Target::Block => "block",
                Target::Reject => "reject",
                Target::Match => "match",
                Target::Device => "device",
            },
            None => "unreadable",
        }
    }

    /// Whether the rule could be read.
    #[must_use]
    pub const fn readable(&self) -> bool {
        self.target.is_some()
    }

    /// Who made the device the rule names and what it is, from the USB ID database: the vendor and the product, the
    /// ones that are known; empty when neither is.
    #[must_use]
    pub fn maker(&self) -> String {
        maker(&self.vendor, &self.product)
    }

    /// The device's name, or its ID, or the empty string: how to name the rule's device.
    #[must_use]
    pub fn label(&self) -> &str {
        if self.name.is_empty() {
            &self.device_id
        } else {
            &self.name
        }
    }

    /// How a line of a list names the rule: its device (see [`Row::label`]), else the rule's own text.
    #[must_use]
    pub fn line_label(&self) -> &str {
        match self.label() {
            "" => &self.text,
            label => label,
        }
    }

    /// Whether the rule's ports (`1-1, 1-2`) include one of `via_names`, a port's kernel names in
    /// the same form. Whole names only: `1-10` is not `1-1`.
    #[must_use]
    pub fn names_port(&self, via_names: &str) -> bool {
        !self.port.is_empty()
            && !via_names.is_empty()
            && self
                .port
                .split(", ")
                .any(|name| via_names.split(", ").any(|via| via == name))
    }
}

/// The rows of a listing, in the policy's order, which is the order the daemon decides in.
#[must_use]
pub fn rows(lines: &[RuleLine], ids: &UsbIds) -> Vec<Row> {
    lines.iter().map(|line| Row::new(line, ids)).collect()
}

/// The changes that turn `old` into `new`, in the order [`Change`] says (removals from the end, then
/// insertions and updates from the start), so a list keeps its place. `None` when the rules
/// that are in both do not come in the same order, which only a reload of the policy does: replace
/// the whole list then.
#[must_use]
pub fn diff(old: &[Row], new: &[Row]) -> Option<Vec<Change>> {
    let kept: Vec<&Row> = old
        .iter()
        .filter(|row| new.iter().any(|n| n.id == row.id))
        .collect();
    let again: Vec<&Row> = new
        .iter()
        .filter(|row| old.iter().any(|o| o.id == row.id))
        .collect();
    if kept.iter().map(|r| r.id).ne(again.iter().map(|r| r.id)) {
        return None;
    }
    let mut changes: Vec<Change> = old
        .iter()
        .enumerate()
        .rev()
        .filter(|(_, row)| !new.iter().any(|n| n.id == row.id))
        .map(|(at, _)| Change::Remove(at))
        .collect();
    let mut cursor = 0;
    for (at, row) in new.iter().enumerate() {
        match kept.get(cursor) {
            Some(same) if same.id == row.id => {
                if **same != *row {
                    changes.push(Change::Update(at));
                }
                cursor += 1;
            }
            _ => changes.push(Change::Insert(at)),
        }
    }
    Some(changes)
}

/// A stable name for a failed call, for the QML to switch on: no UI text.
#[must_use]
pub const fn error_key(error: &Error) -> &'static str {
    match error {
        Error::NotAuthorized => "denied",
        Error::NotRunning | Error::NotReady => "notRunning",
        _ => "error",
    }
}
