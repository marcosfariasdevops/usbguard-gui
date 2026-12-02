//! The `USBGuard` rule language: a typed model, a strict parser and a printer.
//!
//! The language is the one of `USBGuard` 1.1.4 (the grammar in
//! `third_party/usbguard/src/Library/RuleParser/Grammar.hpp`): a target, an optional
//! positional device id, attributes, and an optional trailing `# comment`.
//!
//! # API
//!
//! - [`parse_rule`] (or `str::parse::<Rule>`) is the strict API: it parses exactly one
//!   rule and rejects everything `USBGuard` rejects, with a [`ParseError`] that names the line,
//!   the column and the offending token. A comment-only or blank line is not a rule.
//! - [`Document::parse`] is the file API: it never fails. Blank lines and comments are kept as
//!   they are, and a line the model does not understand (a syntax error, an unknown attribute, a
//!   value Rust cannot hold) becomes [`Line::Unparsed`], which carries the verbatim text and the
//!   error and is printed back unchanged. Nothing is dropped.
//!
//! # Canonical form
//!
//! Printing a [`Rule`] gives its canonical form, which parsing maps back to an equal rule:
//!
//! - single spaces between tokens, no leading or trailing blanks;
//! - attributes in source order, each at most once; a positional device id (`allow 1234:5678`)
//!   is printed as `id 1234:5678` in the position it had;
//! - the hexadecimal digits of an id as they were written ([`IdPart`]; see "Device ids" below),
//!   those of an interface type in lower case, `*` as a wildcard;
//! - a value list with the default operator (`equals`) and one value prints as the bare value
//!   (`name "a"`); otherwise as `[operator ]{ v1 v2 }`, with the default operator omitted;
//! - strings are quoted, a quote and a backslash get a backslash and every byte outside
//!   `0x20..=0x7e` is written as `\xHH` (what `USBGuard` itself prints), so no device-supplied
//!   text can end a string, start a clause or break the line;
//! - condition arguments are kept as written; a trailing comment is printed as ` #` plus its text.
//!
//! Every line of upstream's own good rule set parses and prints to this form, and the form is a
//! fixed point of print then parse.
//!
//! # Equal rules
//!
//! The daemon keeps a rule as its parts, not as its text: it lists the attributes in an order of
//! its own (`RulePrivate::toString`: id, serial, name, hash, parent-hash, via-port, with-interface,
//! if, with-connect-type, label) and keeps no comment. So
//! `allow with-interface 03:*:* id 046d:* # mice` comes back from it as
//! `allow id 046d:* with-interface 03:*:*`. `==` on a [`Rule`] compares what was written,
//! attribute order and comment included; whether two rules are the same rule to the
//! daemon is [`Rule::same_as`], which compares their [`Rule::key`]. The values of an attribute and
//! their order always count (`equals-ordered` reads it), and so does the case of an id.
//!
//! # Device ids
//!
//! `USBGuard` keeps the vendor and the product of an id as the text the rule has and compares them
//! as text (`USBDeviceID::isSubsetOf`), and the kernel reports ids in lower case. So
//! `allow id 046D:C31C` fits no device, and it is not the rule `allow id 046d:c31c`. The model
//! does the same: an id is kept, compared and printed as written, never lower-cased, and
//! [`DeviceId::is_lower_case`] tells the ids that can fit a device from those that cannot. An id
//! made from numbers ([`IdPart::new`], [`DeviceId::exact`]), as every rule the app writes for a
//! device is, is in lower case.
//!
//! # Differences from upstream
//!
//! - `USBGuard`'s grammar accepts `\n`, `\0`, ... in strings but its unescaping then fails, so
//!   only `\"`, `\\` and `\xHH` are valid here too.
//! - Values are Rust strings, so a string whose bytes are not UTF-8 (`name "\xff"`, which a device
//!   can report) reads with U+FFFD in place of what cannot be decoded. The [`Rule`] keeps the bytes
//!   and prints them back as they were, for as long as it keeps the attribute; an [`Attribute`]
//!   printed on its own, or built again from the text, has only the replacement characters.
//! - `random(x)` takes what Rust reads as a number. Upstream reads it with `std::stod`, which also
//!   takes a number followed by anything (`random(0.5x)`) and hexadecimal floats; those are
//!   rejected here. Neither checks that the probability is between 0 and 1.
//! - Trailing blanks on a rule are accepted. A repeated `label`, `true(x)` (an argument where
//!   none is meaningful) and an empty condition argument are rejected.
//! - A line ending in `\r` is not understood and stays unparsed in a [`Document`].

// why: the root helper runs this module; a panic there is a denial of service
#![cfg_attr(not(test), deny(clippy::indexing_slicing))]

mod broad;
mod condition;
mod file;
mod parse;
mod print;

use std::fmt;
use std::str::FromStr;

pub use broad::{Broad, BroadRule, broad_json, broad_kinds, broad_rules};
pub use condition::{Condition, ConditionError, ConditionName};
pub use file::{DISABLED_MARKER, Document, Line};
pub use parse::{ParseError, parse_rule};
pub use print::quote_string;

/// What a rule does with a matching device.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Target {
    Allow,
    Block,
    Reject,
    Match,
    Device,
}

impl Target {
    /// The keyword in the rule language.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::Allow => "allow",
            Self::Block => "block",
            Self::Reject => "reject",
            Self::Match => "match",
            Self::Device => "device",
        }
    }

    #[must_use]
    pub fn from_keyword(word: &str) -> Option<Self> {
        [
            Self::Allow,
            Self::Block,
            Self::Reject,
            Self::Match,
            Self::Device,
        ]
        .into_iter()
        .find(|t| t.keyword() == word)
    }
}

/// How the values of a multi-value attribute are compared with the device's.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SetOp {
    AllOf,
    OneOf,
    NoneOf,
    /// The default when a value list has no operator.
    #[default]
    Equals,
    EqualsOrdered,
    MatchAll,
}

impl SetOp {
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::AllOf => "all-of",
            Self::OneOf => "one-of",
            Self::NoneOf => "none-of",
            Self::Equals => "equals",
            Self::EqualsOrdered => "equals-ordered",
            Self::MatchAll => "match-all",
        }
    }

    #[must_use]
    pub fn from_keyword(word: &str) -> Option<Self> {
        [
            Self::AllOf,
            Self::OneOf,
            Self::NoneOf,
            Self::Equals,
            Self::EqualsOrdered,
            Self::MatchAll,
        ]
        .into_iter()
        .find(|op| op.keyword() == word)
    }
}

/// A non-empty list of values with its set operator.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Multi<T> {
    op: SetOp,
    values: Vec<T>,
}

impl<T> Multi<T> {
    /// One value with the default operator.
    #[must_use]
    pub fn one(value: T) -> Self {
        Self {
            op: SetOp::Equals,
            values: vec![value],
        }
    }

    /// Values with an operator; `None` for an empty list, which the language cannot express.
    #[must_use]
    pub fn new(op: SetOp, values: Vec<T>) -> Option<Self> {
        (!values.is_empty()).then_some(Self { op, values })
    }

    #[must_use]
    pub const fn op(&self) -> SetOp {
        self.op
    }

    #[must_use]
    pub fn values(&self) -> &[T] {
        &self.values
    }
}

/// The vendor or the product of a device id: four hexadecimal digits, kept as the rule wrote
/// them. Two parts are equal when their digits are the same characters, as in the daemon:
/// `046D` is not `046d`.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct IdPart([u8; 4]);

impl IdPart {
    /// The part for a number, in lower case: what the kernel reports and the daemon matches.
    #[must_use]
    pub fn new(value: u16) -> Self {
        const DIGITS: &[u8; 16] = b"0123456789abcdef";
        Self([12, 8, 4, 0].map(|shift| {
            DIGITS
                .get(usize::from((value >> shift) & 0xf))
                .copied()
                .unwrap_or(b'0')
        }))
    }

    /// The part as written; `None` unless `text` is exactly four hexadecimal digits.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let digits: [u8; 4] = text.as_bytes().try_into().ok()?;
        digits
            .iter()
            .all(u8::is_ascii_hexdigit)
            .then_some(Self(digits))
    }

    /// The digits as written.
    #[must_use]
    pub fn as_str(&self) -> &str {
        // why: the digits are ASCII, so this never falls back
        std::str::from_utf8(&self.0).unwrap_or_default()
    }

    /// The number the digits stand for, whatever their case.
    #[must_use]
    pub fn value(self) -> u16 {
        // why: four hexadecimal digits always fit
        u16::from_str_radix(self.as_str(), 16).unwrap_or_default()
    }

    /// Whether no digit is an upper-case letter. Only such a part can equal a device's.
    #[must_use]
    pub fn is_lower_case(self) -> bool {
        !self.0.iter().any(u8::is_ascii_uppercase)
    }
}

impl From<u16> for IdPart {
    fn from(value: u16) -> Self {
        Self::new(value)
    }
}

impl fmt::Debug for IdPart {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "IdPart({})", self.as_str())
    }
}

impl fmt::Display for IdPart {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A USB device id, `vendor:product` in hexadecimal, with `*` as a wildcard. The digits are kept
/// as written (see "Device ids" in the module documentation).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DeviceId {
    /// `*:*`
    Any,
    /// `vvvv:*`
    Vendor(IdPart),
    /// `vvvv:pppp`
    Exact { vendor: IdPart, product: IdPart },
}

impl DeviceId {
    /// The id of a device with these numbers, in lower case.
    #[must_use]
    pub fn exact(vendor: u16, product: u16) -> Self {
        Self::Exact {
            vendor: IdPart::new(vendor),
            product: IdPart::new(product),
        }
    }

    /// Whether the id has no upper-case digit. One that has fits no device: the daemon compares
    /// the digits as text and a device's are in lower case.
    #[must_use]
    pub fn is_lower_case(self) -> bool {
        match self {
            Self::Any => true,
            Self::Vendor(vendor) => vendor.is_lower_case(),
            Self::Exact { vendor, product } => vendor.is_lower_case() && product.is_lower_case(),
        }
    }
}

/// A USB interface type, `class:subclass:protocol` in hexadecimal, with `*` as a wildcard (a
/// wildcard subclass needs a wildcard protocol).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum InterfaceType {
    /// `cc:*:*`
    Class(u8),
    /// `cc:ss:*`
    Subclass(u8, u8),
    /// `cc:ss:pp`
    Protocol(u8, u8, u8),
}

/// The kind of an [`Attribute`]; a rule holds each kind at most once.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AttributeKind {
    Id,
    Name,
    Serial,
    Hash,
    ParentHash,
    ViaPort,
    WithInterface,
    WithConnectType,
    Label,
    If,
}

impl AttributeKind {
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::Id => "id",
            Self::Name => "name",
            Self::Serial => "serial",
            Self::Hash => "hash",
            Self::ParentHash => "parent-hash",
            Self::ViaPort => "via-port",
            Self::WithInterface => "with-interface",
            Self::WithConnectType => "with-connect-type",
            Self::Label => "label",
            Self::If => "if",
        }
    }

    #[must_use]
    pub fn from_keyword(word: &str) -> Option<Self> {
        [
            Self::Id,
            Self::Name,
            Self::Serial,
            Self::Hash,
            Self::ParentHash,
            Self::ViaPort,
            Self::WithInterface,
            Self::WithConnectType,
            Self::Label,
            Self::If,
        ]
        .into_iter()
        .find(|k| k.keyword() == word)
    }
}

/// A rule attribute with its values. Strings are the decoded text (no escapes), with U+FFFD for
/// bytes that are not UTF-8.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Attribute {
    Id(Multi<DeviceId>),
    Name(Multi<String>),
    Serial(Multi<String>),
    Hash(Multi<String>),
    ParentHash(Multi<String>),
    ViaPort(Multi<String>),
    WithInterface(Multi<InterfaceType>),
    WithConnectType(Multi<String>),
    Label(Multi<String>),
    If(Multi<Condition>),
}

impl Attribute {
    #[must_use]
    pub const fn kind(&self) -> AttributeKind {
        match self {
            Self::Id(_) => AttributeKind::Id,
            Self::Name(_) => AttributeKind::Name,
            Self::Serial(_) => AttributeKind::Serial,
            Self::Hash(_) => AttributeKind::Hash,
            Self::ParentHash(_) => AttributeKind::ParentHash,
            Self::ViaPort(_) => AttributeKind::ViaPort,
            Self::WithInterface(_) => AttributeKind::WithInterface,
            Self::WithConnectType(_) => AttributeKind::WithConnectType,
            Self::Label(_) => AttributeKind::Label,
            Self::If(_) => AttributeKind::If,
        }
    }
}

/// An attribute was added to a rule that already has one of its kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DuplicateAttribute(pub AttributeKind);

impl fmt::Display for DuplicateAttribute {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} attribute already defined", self.0.keyword())
    }
}

impl std::error::Error for DuplicateAttribute {}

/// A comment held a line break, which would start another line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InvalidComment;

impl fmt::Display for InvalidComment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a comment cannot contain a line break")
    }
}

impl std::error::Error for InvalidComment {}

/// The bytes of a string value that are not UTF-8, and which value they are.
#[derive(Clone, Debug, PartialEq, Eq)]
struct RawString {
    kind: AttributeKind,
    /// The value's place in the attribute's list.
    at: usize,
    bytes: Vec<u8>,
}

/// The order the daemon lists a rule's attributes in (`RulePrivate::toString`).
const LISTED_ORDER: [AttributeKind; 10] = [
    AttributeKind::Id,
    AttributeKind::Serial,
    AttributeKind::Name,
    AttributeKind::Hash,
    AttributeKind::ParentHash,
    AttributeKind::ViaPort,
    AttributeKind::WithInterface,
    AttributeKind::If,
    AttributeKind::WithConnectType,
    AttributeKind::Label,
];

/// Whether two rule sets are the same to the daemon: the same rules ([`Rule::same_as`]) in the
/// same order.
#[must_use]
pub fn same_rules<'a>(
    left: impl IntoIterator<Item = &'a Rule>,
    right: impl IntoIterator<Item = &'a Rule>,
) -> bool {
    left.into_iter()
        .map(Rule::key)
        .eq(right.into_iter().map(Rule::key))
}

/// One rule: a target, attributes in source order and an optional trailing comment. `==` compares
/// it as written; [`Rule::same_as`] as the daemon keeps it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    target: Target,
    attributes: Vec<Attribute>,
    comment: Option<String>,
    /// What the parser read for the strings that are not UTF-8, so they print back unchanged.
    raw: Vec<RawString>,
}

impl Rule {
    #[must_use]
    pub const fn new(target: Target) -> Self {
        Self {
            target,
            attributes: Vec::new(),
            comment: None,
            raw: Vec::new(),
        }
    }

    #[must_use]
    pub const fn target(&self) -> Target {
        self.target
    }

    pub const fn set_target(&mut self, target: Target) {
        self.target = target;
    }

    #[must_use]
    pub fn attributes(&self) -> &[Attribute] {
        &self.attributes
    }

    #[must_use]
    pub fn attribute(&self, kind: AttributeKind) -> Option<&Attribute> {
        self.attributes.iter().find(|a| a.kind() == kind)
    }

    /// Appends an attribute after the existing ones.
    ///
    /// # Errors
    /// When the rule already has an attribute of that kind.
    pub fn push_attribute(&mut self, attribute: Attribute) -> Result<(), DuplicateAttribute> {
        let kind = attribute.kind();
        if self.attribute(kind).is_some() {
            return Err(DuplicateAttribute(kind));
        }
        self.attributes.push(attribute);
        Ok(())
    }

    /// Removes the attribute of a kind, returning it.
    pub fn remove_attribute(&mut self, kind: AttributeKind) -> Option<Attribute> {
        let at = self.attributes.iter().position(|a| a.kind() == kind)?;
        self.raw.retain(|raw| raw.kind != kind);
        Some(self.attributes.remove(at))
    }

    /// The bytes as written of the string at `at` in the attribute `kind`, when they are not UTF-8.
    fn raw_string(&self, kind: AttributeKind, at: usize) -> Option<&[u8]> {
        self.raw
            .iter()
            .find(|raw| raw.kind == kind && raw.at == at)
            .map(|raw| raw.bytes.as_slice())
    }

    /// The string values of the attribute `kind` as bytes: those the rule was written with where
    /// they are not UTF-8 (the text has U+FFFD there, the same for any such byte), the text's
    /// otherwise. What to compare two rules' strings by. Empty when the rule has no such
    /// attribute or it holds no strings.
    #[must_use]
    pub fn string_bytes(&self, kind: AttributeKind) -> Vec<&[u8]> {
        match self.attribute(kind) {
            Some(
                Attribute::Name(m)
                | Attribute::Serial(m)
                | Attribute::Hash(m)
                | Attribute::ParentHash(m)
                | Attribute::ViaPort(m)
                | Attribute::WithConnectType(m)
                | Attribute::Label(m),
            ) => m
                .values()
                .iter()
                .enumerate()
                .map(|(at, text)| self.raw_string(kind, at).unwrap_or(text.as_bytes()))
                .collect(),
            _ => Vec::new(),
        }
    }

    /// The rule as the daemon keeps and lists it: the attributes in its order and no comment
    /// (see "Equal rules" in the module documentation). The values are untouched.
    #[must_use]
    pub fn as_listed(&self) -> Self {
        let mut attributes = self.attributes.clone();
        attributes.sort_by_key(|a| LISTED_ORDER.iter().position(|kind| *kind == a.kind()));
        Self {
            target: self.target,
            attributes,
            comment: None,
            raw: self.raw.clone(),
        }
    }

    /// What to compare rules by: the text of [`Self::as_listed`]. Two rules with the same key are
    /// one rule to the daemon, whatever the order of their attributes and their comments.
    #[must_use]
    pub fn key(&self) -> String {
        self.as_listed().to_string()
    }

    /// Whether the daemon would keep `other` as this very rule: the same [`Self::key`].
    #[must_use]
    pub fn same_as(&self, other: &Self) -> bool {
        self.key() == other.key()
    }

    /// The trailing comment, the text after the `#`.
    #[must_use]
    pub fn comment(&self) -> Option<&str> {
        self.comment.as_deref()
    }

    /// Sets or clears the trailing comment (the text after the `#`).
    ///
    /// # Errors
    /// When the text holds a line break.
    pub fn set_comment(&mut self, comment: Option<&str>) -> Result<(), InvalidComment> {
        if comment.is_some_and(|c| c.contains(['\n', '\r'])) {
            return Err(InvalidComment);
        }
        self.comment = comment.map(str::to_owned);
        Ok(())
    }
}

/// The most bytes a whole rule set may hold, counting a line break after each rule: the cap the
/// helper, presets, raw text and import share (ADR 0015, #26).
pub const SET_MAX_BYTES: usize = 1024 * 1024;
/// The most rules a whole rule set may hold, for the same callers as [`SET_MAX_BYTES`].
pub const SET_MAX_RULES: usize = 10_000;

/// Why a rule set given as lines was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SetError {
    /// Over [`SET_MAX_RULES`] rules or [`SET_MAX_BYTES`] bytes.
    TooLarge,
    /// A line is not exactly one rule; `line` is 1-based.
    Unparsed { line: usize, error: ParseError },
}

impl fmt::Display for SetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLarge => write!(
                f,
                "the rule set is over {SET_MAX_RULES} rules or {SET_MAX_BYTES} bytes"
            ),
            Self::Unparsed { line, error } => write!(f, "rule {line}: {error}"),
        }
    }
}

impl std::error::Error for SetError {}

/// Parses a whole rule set, one rule per line, with [`parse_rule`]: every line must be a rule (no
/// blank or comment-only line) and the set must be within the caps.
///
/// # Errors
/// [`SetError::TooLarge`], checked before any line is parsed; [`SetError::Unparsed`] for the
/// first line that does not parse.
pub fn parse_set<S: AsRef<str>>(lines: &[S]) -> Result<Vec<Rule>, SetError> {
    let bytes: usize = lines.iter().map(|l| l.as_ref().len() + 1).sum();
    if lines.len() > SET_MAX_RULES || bytes > SET_MAX_BYTES {
        return Err(SetError::TooLarge);
    }
    lines
        .iter()
        .enumerate()
        .map(|(at, text)| {
            parse_rule(text.as_ref()).map_err(|error| SetError::Unparsed {
                line: at + 1,
                error,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests;

impl FromStr for Rule {
    type Err = ParseError;

    fn from_str(s: &str) -> Result<Self, ParseError> {
        parse_rule(s)
    }
}
