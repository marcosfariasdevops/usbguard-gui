//! Evaluating a rule against a connected device the way `USBGuard` 1.1.4 does
//! (`RulePrivate::appliesTo`, `Rule::Attribute::appliesTo` and the `setSolve*` functions in
//! `third_party/usbguard/src/Library`).

use crate::rule::{
    Attribute, Condition, ConditionName, DeviceId, InterfaceType, Multi, Rule, SetOp,
};

/// Whether a rule applies to a device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Yes,
    No,
    /// The attributes fit but a condition in `if` cannot be evaluated without the daemon.
    Maybe,
}

/// A device as rules see it: the values of its device rule, each a set.
///
/// The daemon's own device rule always carries a value for every attribute (an empty string
/// when the device has none), while the rule listed over D-Bus leaves empty ones out; so a text
/// attribute that is missing is the one empty string.
pub struct Subject {
    ids: Vec<DeviceId>,
    serial: Vec<String>,
    name: Vec<String>,
    hash: Vec<String>,
    parent_hash: Vec<String>,
    via_port: Vec<String>,
    connect_type: Vec<String>,
    interfaces: Vec<InterfaceType>,
}

impl Subject {
    /// Reads the attributes of a device rule.
    #[must_use]
    pub fn from_rule(rule: &Rule) -> Self {
        let mut subject = Self {
            ids: Vec::new(),
            serial: vec![String::new()],
            name: vec![String::new()],
            hash: vec![String::new()],
            parent_hash: vec![String::new()],
            via_port: vec![String::new()],
            connect_type: vec![String::new()],
            interfaces: Vec::new(),
        };
        for attribute in rule.attributes() {
            match attribute {
                Attribute::Id(m) => subject.ids = m.values().to_vec(),
                Attribute::Serial(m) => subject.serial = m.values().to_vec(),
                Attribute::Name(m) => subject.name = m.values().to_vec(),
                Attribute::Hash(m) => subject.hash = m.values().to_vec(),
                Attribute::ParentHash(m) => subject.parent_hash = m.values().to_vec(),
                Attribute::ViaPort(m) => subject.via_port = m.values().to_vec(),
                Attribute::WithConnectType(m) => subject.connect_type = m.values().to_vec(),
                Attribute::WithInterface(m) => subject.interfaces = m.values().to_vec(),
                Attribute::Label(_) | Attribute::If(_) => {}
            }
        }
        subject
    }

    #[must_use]
    pub fn hash(&self) -> &str {
        self.hash.first().map_or("", String::as_str)
    }

    #[must_use]
    pub fn parent_hash(&self) -> &str {
        self.parent_hash.first().map_or("", String::as_str)
    }

    #[must_use]
    pub fn interfaces(&self) -> &[InterfaceType] {
        &self.interfaces
    }
}

/// `rule.appliesTo(device)` followed by the rule's conditions, as `appliesToWithConditions`: the
/// conditions are only looked at when every attribute fits. Every attribute the rule leaves out
/// matches anything; `label` is not compared.
#[must_use]
pub fn applies(rule: &Rule, device: &Subject) -> Verdict {
    let mut conditions = None;
    for attribute in rule.attributes() {
        let fits = match attribute {
            Attribute::Id(m) => solve(
                m,
                &device.ids,
                |s, t| id_subset(*s, *t),
                |s, t| id_subset(*t, *s),
            ),
            Attribute::Serial(m) => text(m, &device.serial),
            Attribute::Name(m) => text(m, &device.name),
            Attribute::Hash(m) => text(m, &device.hash),
            Attribute::ParentHash(m) => text(m, &device.parent_hash),
            Attribute::ViaPort(m) => text(m, &device.via_port),
            Attribute::WithConnectType(m) => text(m, &device.connect_type),
            Attribute::WithInterface(m) => solve(
                m,
                &device.interfaces,
                |s, t| interface_applies(*s, *t),
                |s, t| interface_applies(*s, *t),
            ),
            Attribute::Label(_) => true,
            Attribute::If(m) => {
                conditions = Some(m);
                true
            }
        };
        if !fits {
            return Verdict::No;
        }
    }
    conditions.map_or(Verdict::Yes, conditions_verdict)
}

/// Text values: equal is "subset"; the superset predicate (used by `match-all`) is not
/// implemented upstream and always says yes.
fn text(rule: &Multi<String>, device: &[String]) -> bool {
    solve(rule, device, |s, t| s == t, |_, _| true)
}

/// `USBDeviceID::isSubsetOf`: a wildcard in the source fits anything; a value must be equal
/// (so a wildcard in the target fits no value).
fn id_subset(source: DeviceId, target: DeviceId) -> bool {
    let parts = |id: DeviceId| match id {
        DeviceId::Any => (None, None),
        DeviceId::Vendor(v) => (Some(v), None),
        DeviceId::Exact { vendor, product } => (Some(vendor), Some(product)),
    };
    let (sv, sp) = parts(source);
    let (tv, tp) = parts(target);
    if sv.is_some() && sv != tv {
        return false;
    }
    sp.is_none() || sp == tp
}

/// `USBInterfaceType::appliesTo`: the source's own fields must equal the target's.
fn interface_applies(source: InterfaceType, target: InterfaceType) -> bool {
    let parts = |i: InterfaceType| match i {
        InterfaceType::Class(c) => (c, None, None),
        InterfaceType::Subclass(c, s) => (c, Some(s), None),
        InterfaceType::Protocol(c, s, p) => (c, Some(s), Some(p)),
    };
    let (sc, ss, sp) = parts(source);
    let (tc, ts, tp) = parts(target);
    sc == tc && (ss.is_none() || ss == ts) && (sp.is_none() || sp == tp)
}

/// The `setSolve*` functions: `rule` is the source set, `device` the target set.
fn solve<T>(
    rule: &Multi<T>,
    device: &[T],
    subset: impl Fn(&T, &T) -> bool,
    superset: impl Fn(&T, &T) -> bool,
) -> bool {
    let source = rule.values();
    let covered = |s: &T| device.iter().any(|t| subset(s, t));
    match rule.op() {
        SetOp::AllOf => source.iter().all(covered),
        SetOp::OneOf => source.iter().any(covered),
        SetOp::NoneOf => !source.iter().any(covered),
        // Upstream compares the sizes too: `equals { a }` does not match a device with `a` and `b`.
        SetOp::Equals => source.len() == device.len() && source.iter().all(covered),
        SetOp::EqualsOrdered => {
            source.len() == device.len() && source.iter().zip(device).all(|(s, t)| subset(s, t))
        }
        SetOp::MatchAll => device.iter().all(|t| source.iter().any(|s| superset(s, t))),
    }
}

/// What `if` decides. Only `true` and `false` (negated or not) can be known offline; `random`,
/// `localtime`, `allowed-matches`, `rule-applied` and `rule-evaluated` depend on the clock, on chance or
/// on what the daemon evaluated before, so they are unknown. The set operator then combines the
/// known values as the daemon does: `one-of` needs one true, `none-of` none, the others all.
fn conditions_verdict(conditions: &Multi<Condition>) -> Verdict {
    let values: Vec<Option<bool>> = conditions
        .values()
        .iter()
        .map(|c| match c.name() {
            ConditionName::True => Some(!c.negated()),
            ConditionName::False => Some(c.negated()),
            _ => None,
        })
        .collect();
    let trues = values.iter().filter(|v| **v == Some(true)).count();
    let falses = values.iter().filter(|v| **v == Some(false)).count();
    let unknown = values.len() - trues - falses;
    let (yes, no) = match conditions.op() {
        SetOp::OneOf => (trues > 0, trues == 0 && unknown == 0),
        SetOp::NoneOf => (trues == 0 && unknown == 0, trues > 0),
        _ => (falses == 0 && unknown == 0, falses > 0),
    };
    if yes {
        Verdict::Yes
    } else if no {
        Verdict::No
    } else {
        Verdict::Maybe
    }
}
