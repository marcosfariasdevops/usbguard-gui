//! Which rules are broad: a rule that lets in more than the device the user has in mind, or one
//! `USBGuard` cannot apply (#72). The app highlights them in the review of an apply and after an
//! import, and marks an imported preset "not reviewed" until its first apply.
//!
//! A rule is judged by itself, from its target and attributes; no device or other rule is read.
//!
//! # What is broad
//!
//! Only an `allow` rule widens the policy, so only an `allow` rule is broad for what it matches.
//! A `block` or `reject` rule is never broad, however wide: `block` alone is the usual last rule
//! of a policy, and a wide one can only keep a device out. The exception is a rule `USBGuard` cannot
//! apply at all, which is flagged whatever the target says.
//!
//! For an `allow` rule, the kinds are (a `label` is only a tag and counts for nothing):
//!
//! - [`Broad::Bare`]: no attribute but a `label` or an `if`, so it allows every device.
//! - [`Broad::InterfaceOnly`]: a `with-interface` is the only attribute that selects (besides a
//!   `label` or an `if`), so it allows every device with that kind of interface, from any maker.
//! - [`Broad::NoId`]: neither of the above, and no `id` that names a vendor and no `hash` (a
//!   `none-of` list names what is left out, so it does not count), so the rule does not name the device (for example one by name or port only). A name is text a device
//!   supplies itself, and a port is a place, not a device.
//! - [`Broad::Condition`]: an `if` clause, so whether it allows depends on something the preset
//!   does not show (the time, a rule that matched, chance).
//!
//! [`Broad::Bare`] and [`Broad::InterfaceOnly`] are the narrower words, and [`Broad::NoId`] is left
//! out when one of them applies; [`Broad::Condition`] comes with any. A rule `USBGuard` cannot apply
//! (target `match` or `device`, which the daemon takes only to list devices) is
//! [`Broad::Unappliable`] alone.

use super::{Attribute, AttributeKind, DeviceId, Rule, SetOp, Target};

/// One reason a rule is broad; see the module documentation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Broad {
    /// `allow` with nothing to select a device by.
    Bare,
    /// `allow` selecting by `with-interface` alone.
    InterfaceOnly,
    /// `allow` that names neither a vendor (`id`) nor a device (`hash`).
    NoId,
    /// `allow` with an `if` clause.
    Condition,
    /// Target `match` or `device`, which `USBGuard` cannot apply.
    Unappliable,
}

impl Broad {
    /// A stable name for the QML: no UI text.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Bare => "bare",
            Self::InterfaceOnly => "interfaceOnly",
            Self::NoId => "noId",
            Self::Condition => "condition",
            Self::Unappliable => "unappliable",
        }
    }
}

/// The ways `rule` is broad, in the order of [`Broad`]; empty when it is not.
#[must_use]
pub fn broad_kinds(rule: &Rule) -> Vec<Broad> {
    match rule.target() {
        Target::Match | Target::Device => return vec![Broad::Unappliable],
        Target::Block | Target::Reject => return Vec::new(),
        Target::Allow => {}
    }
    let has = |kind| rule.attribute(kind).is_some();
    let selecting = rule
        .attributes()
        .iter()
        .filter(|a| !matches!(a.kind(), AttributeKind::Label | AttributeKind::If))
        .count();
    // a `none-of` list names what is left out, not the device
    let names_vendor = matches!(
        rule.attribute(AttributeKind::Id),
        Some(Attribute::Id(ids)) if ids.op() != SetOp::NoneOf
            && ids.values().iter().all(|id| *id != DeviceId::Any)
    );
    let names_hash = matches!(
        rule.attribute(AttributeKind::Hash),
        Some(Attribute::Hash(hashes)) if hashes.op() != SetOp::NoneOf
    );
    let mut kinds = Vec::new();
    if selecting == 0 {
        kinds.push(Broad::Bare);
    } else if selecting == 1 && has(AttributeKind::WithInterface) {
        kinds.push(Broad::InterfaceOnly);
    } else if !names_vendor && !names_hash {
        kinds.push(Broad::NoId);
    }
    if has(AttributeKind::If) {
        kinds.push(Broad::Condition);
    }
    kinds
}

/// A broad rule and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BroadRule {
    /// The rule as the daemon lists it ([`Rule::key`]).
    pub rule: String,
    pub kinds: Vec<Broad>,
    /// Set by the apply review ([`crate::active::review`]): the rule is in the live policy
    /// already, so applying does not add it. `false` everywhere else.
    pub live: bool,
}

/// The broad ones among `rules`, in their order.
pub fn broad_rules<'a>(rules: impl IntoIterator<Item = &'a Rule>) -> Vec<BroadRule> {
    rules
        .into_iter()
        .filter_map(|rule| {
            let kinds = broad_kinds(rule);
            (!kinds.is_empty()).then(|| BroadRule {
                rule: rule.key(),
                kinds,
                live: false,
            })
        })
        .collect()
}

/// `rules` as a JSON array of `{"rule": text, "kinds": [key..], "live": bool}` ([`Broad::key`]), for the QML.
#[must_use]
pub fn broad_json(rules: &[BroadRule]) -> String {
    serde_json::Value::Array(
        rules
            .iter()
            .map(|b| {
                serde_json::json!({
                    "rule": b.rule,
                    "kinds": b.kinds.iter().map(|k| k.key()).collect::<Vec<_>>(),
                    "live": b.live,
                })
            })
            .collect(),
    )
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rule::parse_rule;

    const NONE: [Broad; 0] = [];

    fn kinds(text: &str) -> Vec<Broad> {
        broad_kinds(&parse_rule(text).unwrap_or_else(|e| panic!("{text}: {e}")))
    }

    #[test]
    fn a_bare_allow_allows_every_device() {
        assert_eq!(kinds("allow"), [Broad::Bare]);
        assert_eq!(kinds("allow label \"x\""), [Broad::Bare]);
    }

    #[test]
    fn an_allow_by_interface_alone() {
        assert_eq!(kinds("allow with-interface 03:*:*"), [Broad::InterfaceOnly]);
        assert_eq!(
            kinds("allow with-interface one-of { 03:01:01 03:01:02 }"),
            [Broad::InterfaceOnly]
        );
    }

    #[test]
    fn an_allow_that_names_no_vendor_or_device() {
        assert_eq!(kinds("allow name \"Dock\""), [Broad::NoId]);
        assert_eq!(kinds("allow via-port \"1-2\""), [Broad::NoId]);
        assert_eq!(kinds("allow id *:*"), [Broad::NoId]);
        assert_eq!(kinds("allow id *:* with-interface 03:*:*"), [Broad::NoId]);
        assert_eq!(
            kinds("allow with-interface 03:*:* via-port \"1-2\""),
            [Broad::NoId]
        );
    }

    #[test]
    fn a_vendor_or_a_hash_names_the_device() {
        assert_eq!(kinds("allow id 046d:c31c"), NONE);
        assert_eq!(kinds("allow id 046d:*"), NONE);
        assert_eq!(kinds("allow id 046d:c31c with-interface 03:*:*"), NONE);
        assert_eq!(kinds("allow hash \"abc\""), NONE);
        assert_eq!(kinds("allow serial \"123\" name \"x\""), [Broad::NoId]);
    }

    #[test]
    fn a_none_of_id_or_hash_does_not_name_the_device() {
        assert_eq!(kinds("allow id none-of { 046d:c31c }"), [Broad::NoId]);
        assert_eq!(kinds("allow hash none-of { \"abc\" }"), [Broad::NoId]);
        assert_eq!(kinds("allow hash one-of { \"abc\" \"def\" }"), NONE);
    }

    #[test]
    fn a_condition_comes_with_any_other_kind() {
        assert_eq!(
            kinds("allow id 046d:c31c if localtime(08:00-17:00)"),
            [Broad::Condition]
        );
        assert_eq!(kinds("allow if true"), [Broad::Bare, Broad::Condition]);
        assert_eq!(
            kinds("allow name \"x\" if !false"),
            [Broad::NoId, Broad::Condition]
        );
    }

    #[test]
    fn match_and_device_cannot_be_applied() {
        assert_eq!(kinds("match"), [Broad::Unappliable]);
        assert_eq!(kinds("device id 046d:c31c"), [Broad::Unappliable]);
    }

    #[test]
    fn a_block_or_a_reject_is_never_broad() {
        for text in [
            "block",
            "reject",
            "block with-interface 08:*:*",
            "reject if true",
            "block name \"x\"",
        ] {
            assert_eq!(kinds(text), NONE, "{text}");
        }
    }

    #[test]
    fn the_json_names_the_rule_and_the_kinds() {
        let rule = parse_rule("allow if true").expect("a rule");
        assert_eq!(
            broad_json(&broad_rules([&rule])),
            r#"[{"kinds":["bare","condition"],"live":false,"rule":"allow if true"}]"#
        );
        assert_eq!(broad_json(&[]), "[]");
    }

    #[test]
    fn broad_rules_keep_the_order_and_the_daemons_text() {
        let rules: Vec<Rule> = [
            "allow id 046d:c31c",
            "allow with-interface 03:*:* # mice",
            "block",
        ]
        .iter()
        .map(|t| parse_rule(t).expect("a rule"))
        .collect();
        assert_eq!(
            broad_rules(&rules),
            [BroadRule {
                rule: "allow with-interface 03:*:*".to_owned(),
                kinds: vec![Broad::InterfaceOnly],
                live: false,
            }]
        );
    }
}
