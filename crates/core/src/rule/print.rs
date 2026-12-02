//! The printer: the canonical form described in the module documentation.

use std::fmt::{self, Display, Formatter, Write};

use super::{Attribute, Condition, DeviceId, InterfaceType, Multi, Rule, SetOp};

/// Quotes a string for a rule the way `USBGuard` does: a quote and a backslash get a backslash and
/// every byte outside `0x20..=0x7e` (controls, line breaks, non-ASCII text) is written as `\xHH`,
/// so the result is always one token that no text can end early.
#[must_use]
pub fn quote_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    // why: writing to a String cannot fail
    let _ = write_quoted(&mut out, text.as_bytes());
    out
}

fn write_quoted(out: &mut impl Write, text: &[u8]) -> fmt::Result {
    out.write_char('"')?;
    for &b in text {
        match b {
            b'"' => out.write_str("\\\"")?,
            b'\\' => out.write_str("\\\\")?,
            0x20..=0x7e => out.write_char(char::from(b))?,
            _ => write!(out, "\\x{b:02x}")?,
        }
    }
    out.write_char('"')
}

fn write_multi<T>(
    f: &mut Formatter<'_>,
    name: &str,
    multi: &Multi<T>,
    mut value: impl FnMut(&mut Formatter<'_>, usize, &T) -> fmt::Result,
) -> fmt::Result {
    f.write_str(name)?;
    f.write_char(' ')?;
    if let [only] = multi.values.as_slice()
        && multi.op == SetOp::Equals
    {
        return value(f, 0, only);
    }
    if multi.op != SetOp::Equals {
        write!(f, "{} ", multi.op.keyword())?;
    }
    f.write_str("{ ")?;
    for (at, v) in multi.values.iter().enumerate() {
        value(f, at, v)?;
        f.write_char(' ')?;
    }
    f.write_char('}')
}

/// The id as written: its digits are not lower-cased.
impl Display for DeviceId {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Any => f.write_str("*:*"),
            Self::Vendor(vendor) => write!(f, "{vendor}:*"),
            Self::Exact { vendor, product } => write!(f, "{vendor}:{product}"),
        }
    }
}

impl Display for InterfaceType {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Class(c) => write!(f, "{c:02x}:*:*"),
            Self::Subclass(c, s) => write!(f, "{c:02x}:{s:02x}:*"),
            Self::Protocol(c, s, p) => write!(f, "{c:02x}:{s:02x}:{p:02x}"),
        }
    }
}

impl Display for Condition {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        if self.negated() {
            f.write_char('!')?;
        }
        f.write_str(self.name().keyword())?;
        if let Some(arg) = self.argument() {
            write!(f, "({arg})")?;
        }
        Ok(())
    }
}

/// Writes an attribute. `raw` gives the bytes of the string at an index when the rule kept them
/// (they are not UTF-8); the others are written from their text.
fn write_attribute<'a>(
    f: &mut Formatter<'_>,
    attribute: &Attribute,
    raw: impl Fn(usize) -> Option<&'a [u8]>,
) -> fmt::Result {
    let name = attribute.kind().keyword();
    let text = |f: &mut Formatter<'_>, at: usize, s: &String| match raw(at) {
        Some(bytes) => write_quoted(f, bytes),
        None => write_quoted(f, s.as_bytes()),
    };
    match attribute {
        Attribute::Id(m) => write_multi(f, name, m, |f, _, v| v.fmt(f)),
        Attribute::WithInterface(m) => write_multi(f, name, m, |f, _, v| v.fmt(f)),
        Attribute::If(m) => write_multi(f, name, m, |f, _, v| v.fmt(f)),
        Attribute::Name(m)
        | Attribute::Serial(m)
        | Attribute::Hash(m)
        | Attribute::ParentHash(m)
        | Attribute::ViaPort(m)
        | Attribute::WithConnectType(m)
        | Attribute::Label(m) => write_multi(f, name, m, text),
    }
}

impl Display for Attribute {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write_attribute(f, self, |_| None)
    }
}

impl Display for Rule {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(self.target().keyword())?;
        for attribute in self.attributes() {
            f.write_char(' ')?;
            write_attribute(f, attribute, |at| self.raw_string(attribute.kind(), at))?;
        }
        if let Some(comment) = self.comment() {
            write!(f, " #{comment}")?;
        }
        Ok(())
    }
}
