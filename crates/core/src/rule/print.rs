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
    let _ = write_quoted(&mut out, text);
    out
}

fn write_quoted(out: &mut impl Write, text: &str) -> fmt::Result {
    out.write_char('"')?;
    for b in text.bytes() {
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
    mut value: impl FnMut(&mut Formatter<'_>, &T) -> fmt::Result,
) -> fmt::Result {
    f.write_str(name)?;
    f.write_char(' ')?;
    if multi.values.len() == 1 && multi.op == SetOp::Equals {
        return value(f, &multi.values[0]);
    }
    if multi.op != SetOp::Equals {
        write!(f, "{} ", multi.op.keyword())?;
    }
    f.write_str("{ ")?;
    for v in &multi.values {
        value(f, v)?;
        f.write_char(' ')?;
    }
    f.write_char('}')
}

impl Display for DeviceId {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Any => f.write_str("*:*"),
            Self::Vendor(v) => write!(f, "{v:04x}:*"),
            Self::Exact { vendor, product } => write!(f, "{vendor:04x}:{product:04x}"),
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

impl Display for Attribute {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let name = self.kind().keyword();
        let text = |f: &mut Formatter<'_>, s: &String| write_quoted(f, s);
        match self {
            Self::Id(m) => write_multi(f, name, m, |f, v| v.fmt(f)),
            Self::WithInterface(m) => write_multi(f, name, m, |f, v| v.fmt(f)),
            Self::If(m) => write_multi(f, name, m, |f, v| v.fmt(f)),
            Self::Name(m)
            | Self::Serial(m)
            | Self::Hash(m)
            | Self::ParentHash(m)
            | Self::ViaPort(m)
            | Self::WithConnectType(m)
            | Self::Label(m) => write_multi(f, name, m, text),
        }
    }
}

impl Display for Rule {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(self.target().keyword())?;
        for attribute in self.attributes() {
            write!(f, " {attribute}")?;
        }
        if let Some(comment) = self.comment() {
            write!(f, " #{comment}")?;
        }
        Ok(())
    }
}
