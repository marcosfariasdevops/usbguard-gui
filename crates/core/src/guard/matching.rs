//! Evaluating a rule against a connected device the way `USBGuard` 1.1.4 does
//! (`RulePrivate::appliesTo`, `Rule::Attribute::appliesTo` and the `setSolve*` functions in
//! `third_party/usbguard/src/Library`).

use crate::rule::{
    Attribute, AttributeKind, Condition, ConditionName, DeviceId, InterfaceType, Multi, Rule, SetOp,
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
/// The daemon's device rule carries a value for every text attribute, over D-Bus too: an empty
/// string when the device has none (`serial ""`). A text attribute that is missing all the same
/// (a rule written by hand) is read as that one empty string.
///
/// Texts are bytes, as the daemon compares them: a name or serial need not be UTF-8, and two that
/// differ only there read as the same text ([`Rule::string_bytes`]).
pub struct Subject {
    ids: Vec<DeviceId>,
    serial: Vec<Vec<u8>>,
    name: Vec<Vec<u8>>,
    hash: Vec<Vec<u8>>,
    parent_hash: Vec<Vec<u8>>,
    via_port: Vec<Vec<u8>>,
    connect_type: Vec<Vec<u8>>,
    interfaces: Vec<InterfaceType>,
}

impl Subject {
    /// Reads the attributes of a device rule.
    #[must_use]
    pub fn from_rule(rule: &Rule) -> Self {
        let texts = |kind| {
            if rule.attribute(kind).is_some() {
                rule.string_bytes(kind)
                    .into_iter()
                    .map(<[u8]>::to_vec)
                    .collect()
            } else {
                vec![Vec::new()]
            }
        };
        let mut subject = Self {
            ids: Vec::new(),
            serial: texts(AttributeKind::Serial),
            name: texts(AttributeKind::Name),
            hash: texts(AttributeKind::Hash),
            parent_hash: texts(AttributeKind::ParentHash),
            via_port: texts(AttributeKind::ViaPort),
            connect_type: texts(AttributeKind::WithConnectType),
            interfaces: Vec::new(),
        };
        for attribute in rule.attributes() {
            match attribute {
                Attribute::Id(m) => subject.ids = m.values().to_vec(),
                Attribute::WithInterface(m) => subject.interfaces = m.values().to_vec(),
                _ => {}
            }
        }
        subject
    }

    #[must_use]
    pub fn hash(&self) -> &[u8] {
        self.hash.first().map_or(&[], Vec::as_slice)
    }

    #[must_use]
    pub fn parent_hash(&self) -> &[u8] {
        self.parent_hash.first().map_or(&[], Vec::as_slice)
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
                m.op(),
                m.values(),
                &device.ids,
                |s, t| id_subset(*s, *t),
                |s, t| id_subset(*t, *s),
            ),
            Attribute::Serial(m) => text(rule, attribute, m, &device.serial),
            Attribute::Name(m) => text(rule, attribute, m, &device.name),
            Attribute::Hash(m) => text(rule, attribute, m, &device.hash),
            Attribute::ParentHash(m) => text(rule, attribute, m, &device.parent_hash),
            Attribute::ViaPort(m) => text(rule, attribute, m, &device.via_port),
            Attribute::WithConnectType(m) => text(rule, attribute, m, &device.connect_type),
            Attribute::WithInterface(m) => solve(
                m.op(),
                m.values(),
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
/// implemented upstream and always says yes. Compared as bytes, the rule's as it wrote them.
fn text(rule: &Rule, attribute: &Attribute, values: &Multi<String>, device: &[Vec<u8>]) -> bool {
    let source = rule.string_bytes(attribute.kind());
    solve(
        values.op(),
        &source,
        device,
        |s, t| *s == t.as_slice(),
        |_, _| true,
    )
}

/// `USBDeviceID::isSubsetOf`: a wildcard in the source fits anything; a value must be equal
/// (so a wildcard in the target fits no value). Equal is equal as text, as upstream compares its
/// strings: `046D` in a rule does not fit a device's `046d`.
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

/// Whether the `id` of `rule` can fit no device because of an upper-case digit: the kernel reports
/// ids in lower case and the daemon compares them as text, so a value with an upper-case digit
/// covers no device's id. With `one-of` every value must be such a one; with `none-of` the rule
/// still fits. `match-all` compares the other way round (a device's id must be a subset of a
/// value), so a value with a wildcard fits no device either: `match-all { 046d:* }` matches none.
/// Such a rule decides nothing, whatever else it says.
#[must_use]
pub fn id_fits_no_device(rule: &Rule) -> bool {
    let Some(Attribute::Id(ids)) = rule.attribute(AttributeKind::Id) else {
        return false;
    };
    let mut dead = ids.values().iter().map(|id| !id.is_lower_case());
    match ids.op() {
        SetOp::NoneOf => false,
        SetOp::OneOf => dead.all(|d| d),
        // why: not `dead`: here a wildcard value is dead too, and `dead` only knows upper case
        SetOp::MatchAll => ids
            .values()
            .iter()
            .all(|id| !id.is_lower_case() || !matches!(id, DeviceId::Exact { .. })),
        SetOp::AllOf | SetOp::Equals | SetOp::EqualsOrdered => dead.any(|d| d),
    }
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
fn solve<S, T>(
    op: SetOp,
    source: &[S],
    device: &[T],
    subset: impl Fn(&S, &T) -> bool,
    superset: impl Fn(&S, &T) -> bool,
) -> bool {
    let covered = |s: &S| device.iter().any(|t| subset(s, t));
    match op {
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
