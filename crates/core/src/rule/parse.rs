//! The rule parser: one hand-written pass over a line, following `USBGuard`'s grammar.

use std::fmt;

use super::{
    Attribute, AttributeKind, Condition, ConditionName, DeviceId, IdPart, InterfaceType, Multi,
    RawString, Rule, SetOp, Target,
};

/// Why a rule was rejected, and where.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseError {
    /// 1-based; always 1 from [`parse_rule`], the line of the file from a [`Document`](super::Document).
    pub line: usize,
    /// 1-based, in characters.
    pub column: usize,
    /// The text at the error up to the next blank (at most 40 characters); empty at the end of
    /// the line.
    pub token: String,
    pub message: String,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "line {}, column {}: {}",
            self.line, self.column, self.message
        )?;
        if self.token.is_empty() {
            f.write_str(" (at the end of the line)")
        } else {
            write!(f, " (at `{}`)", self.token)
        }
    }
}

impl std::error::Error for ParseError {}

/// Parses one rule, strictly.
///
/// # Errors
/// A [`ParseError`] for anything `USBGuard` 1.1.4 rejects (see the module documentation for the
/// few differences), including a blank or comment-only line.
pub fn parse_rule(input: &str) -> Result<Rule, ParseError> {
    Parser {
        src: input,
        pos: 0,
        index: 0,
        raw: Vec::new(),
    }
    .rule()
}

type Res<T> = Result<T, ParseError>;

struct Parser<'a> {
    src: &'a str,
    pos: usize,
    /// Where the value being read stands in its attribute's list.
    index: usize,
    /// The strings of the attribute being read whose bytes are not UTF-8: the index, the bytes.
    raw: Vec<(usize, Vec<u8>)>,
}

const fn is_blank(c: char) -> bool {
    c == ' ' || c == '\t'
}

impl<'a> Parser<'a> {
    fn rest(&self) -> &'a str {
        self.src.get(self.pos..).unwrap_or_default()
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn fail<T>(&self, at: usize, message: impl Into<String>) -> Res<T> {
        let before = self.src.get(..at).unwrap_or_default();
        let token: String = self
            .src
            .get(at..)
            .unwrap_or_default()
            .split(is_blank)
            .next()
            .unwrap_or_default()
            .chars()
            .take(40)
            .collect();
        Err(ParseError {
            line: 1,
            column: before.chars().count() + 1,
            token,
            message: message.into(),
        })
    }

    /// Skips blanks; whether there were any.
    fn skip_blanks(&mut self) -> bool {
        let rest = self.rest();
        let skipped = rest.len() - rest.trim_start_matches(is_blank).len();
        self.pos += skipped;
        skipped > 0
    }

    /// A run of letters, digits and dashes.
    fn word(&mut self) -> &'a str {
        let rest = self.rest();
        let len = rest
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
            .unwrap_or(rest.len());
        self.pos += len;
        rest.get(..len).unwrap_or_default()
    }

    fn rule(&mut self) -> Res<Rule> {
        if let Some(at) = self.src.find(['\n', '\r']) {
            return self.fail(at, "a rule is a single line");
        }
        let start = self.pos;
        let word = self.word();
        let Some(target) = Target::from_keyword(word) else {
            return self.fail(
                start,
                "expected a rule target (allow, block, reject, match or device)",
            );
        };
        let mut rule = Rule::new(target);
        let mut first = true;
        loop {
            let blank = self.skip_blanks();
            match self.peek() {
                None => break,
                Some('#') => {
                    self.pos += 1;
                    rule.comment = Some(self.rest().to_owned());
                    break;
                }
                Some(_) if !blank => return self.fail(self.pos, "expected whitespace"),
                Some(_) => {}
            }
            let at = self.pos;
            let attribute = if first
                && self
                    .peek()
                    .is_some_and(|c| c.is_ascii_hexdigit() || c == '*')
            {
                Attribute::Id(Multi::one(self.device_id()?))
            } else {
                self.attribute()?
            };
            first = false;
            let kind = attribute.kind();
            if let Err(e) = rule.push_attribute(attribute) {
                return self.fail(at, e.to_string());
            }
            for (at, bytes) in self.raw.drain(..) {
                rule.raw.push(RawString { kind, at, bytes });
            }
        }
        Ok(rule)
    }

    fn attribute(&mut self) -> Res<Attribute> {
        let start = self.pos;
        let word = self.word();
        if word.is_empty() {
            return self.fail(start, "expected an attribute");
        }
        let Some(kind) = AttributeKind::from_keyword(word) else {
            return self.fail(start, format!("unknown attribute {word}"));
        };
        if !self.skip_blanks() {
            return self.fail(
                self.pos,
                format!("expected whitespace and a value after {word}"),
            );
        }
        Ok(match kind {
            AttributeKind::Id => Attribute::Id(self.multi(Self::device_id)?),
            AttributeKind::Name => Attribute::Name(self.multi(Self::string)?),
            AttributeKind::Serial => Attribute::Serial(self.multi(Self::string)?),
            AttributeKind::Hash => Attribute::Hash(self.multi(Self::string)?),
            AttributeKind::ParentHash => Attribute::ParentHash(self.multi(Self::string)?),
            AttributeKind::ViaPort => Attribute::ViaPort(self.multi(Self::string)?),
            AttributeKind::WithInterface => {
                Attribute::WithInterface(self.multi(Self::interface_type)?)
            }
            AttributeKind::WithConnectType => Attribute::WithConnectType(self.multi(Self::string)?),
            AttributeKind::Label => Attribute::Label(self.multi(Self::string)?),
            AttributeKind::If => Attribute::If(self.multi(Self::condition)?),
        })
    }

    /// A single value, or an optional set operator and a braced list of values.
    fn multi<T>(&mut self, mut value: impl FnMut(&mut Self) -> Res<T>) -> Res<Multi<T>> {
        let mut op = SetOp::Equals;
        let mut braced = self.peek() == Some('{');
        if !braced && self.peek().is_some_and(|c| c.is_ascii_lowercase()) {
            let save = self.pos;
            if let Some(found) = SetOp::from_keyword(self.word()) {
                op = found;
                if !self.skip_blanks() || self.peek() != Some('{') {
                    return self.fail(self.pos, "expected { after the set operator");
                }
                braced = true;
            } else {
                self.pos = save;
            }
        }
        self.index = 0;
        if !braced {
            return Ok(Multi::one(value(self)?));
        }
        self.pos += 1;
        self.skip_blanks();
        let mut values = Vec::new();
        loop {
            match self.peek() {
                None => return self.fail(self.pos, "expected } to close the list"),
                Some('}') if !values.is_empty() => break,
                Some('}') => return self.fail(self.pos, "expected a value, the list is empty"),
                Some(_) => {}
            }
            self.index = values.len();
            values.push(value(self)?);
            if !self.skip_blanks() && self.peek() != Some('}') {
                return self.fail(self.pos, "expected whitespace or }");
            }
        }
        self.pos += 1;
        Ok(Multi { op, values })
    }

    /// The text of a value that ends at a blank, a brace or a comment.
    fn bare_token(&mut self) -> (usize, &'a str) {
        let start = self.pos;
        let rest = self.rest();
        let len = rest
            .find(|c: char| is_blank(c) || c == '}' || c == '#')
            .unwrap_or(rest.len());
        self.pos += len;
        (start, rest.get(..len).unwrap_or_default())
    }

    /// A device id, its digits kept as written: the daemon compares them as text.
    fn device_id(&mut self) -> Res<DeviceId> {
        let (start, token) = self.bare_token();
        let invalid = || {
            self.fail(
                start,
                "invalid device id, expected vvvv:pppp or * as in 1234:5678, 1234:* or *:*",
            )
        };
        let Some((vendor, product)) = token.split_once(':') else {
            return invalid();
        };
        let field = |s: &str| match s {
            "*" => Some(None),
            _ => IdPart::parse(s).map(Some),
        };
        match (field(vendor), field(product)) {
            (Some(None), Some(None)) => Ok(DeviceId::Any),
            (Some(Some(vendor)), Some(None)) => Ok(DeviceId::Vendor(vendor)),
            (Some(Some(vendor)), Some(Some(product))) => Ok(DeviceId::Exact { vendor, product }),
            _ => invalid(),
        }
    }

    fn interface_type(&mut self) -> Res<InterfaceType> {
        let (start, token) = self.bare_token();
        let invalid = || {
            self.fail(
                start,
                "invalid interface type, expected cc:ss:pp where ss and pp may be *",
            )
        };
        let parts: Vec<&str> = token.split(':').collect();
        let [class, subclass, protocol] = parts[..] else {
            return invalid();
        };
        let field = |s: &str| match s {
            "*" => Some(None),
            _ => hex::<u8>(s, 2).map(Some),
        };
        match (hex::<u8>(class, 2), field(subclass), field(protocol)) {
            (Some(c), Some(None), Some(None)) => Ok(InterfaceType::Class(c)),
            (Some(c), Some(Some(s)), Some(None)) => Ok(InterfaceType::Subclass(c, s)),
            (Some(c), Some(Some(s)), Some(Some(p))) => Ok(InterfaceType::Protocol(c, s, p)),
            _ => invalid(),
        }
    }

    /// A quoted string; only `\"`, `\\` and `\xHH` are escapes (what `USBGuard`'s unescaping accepts).
    /// Bytes that are not UTF-8 (a device's name or serial can hold any) read as U+FFFD, and are
    /// kept in [`Self::raw`] so the rule prints them back.
    fn string(&mut self) -> Res<String> {
        let start = self.pos;
        if self.peek() != Some('"') {
            return self.fail(start, "expected a quoted string");
        }
        let bytes = self.src.as_bytes();
        let mut out = Vec::new();
        let mut i = start + 1;
        loop {
            let Some(&b) = bytes.get(i) else {
                return self.fail(start, "unterminated string, expected a closing quote");
            };
            match b {
                b'"' => break,
                b'\\' => match bytes.get(i + 1) {
                    Some(&e @ (b'"' | b'\\')) => {
                        out.push(e);
                        i += 2;
                    }
                    Some(b'x') => {
                        let digits = self.src.get(i + 2..i + 4).and_then(|h| hex::<u8>(h, 2));
                        let Some(byte) = digits else {
                            return self.fail(
                                i,
                                "invalid \\xHH escape, HH must be two hexadecimal digits",
                            );
                        };
                        out.push(byte);
                        i += 4;
                    }
                    _ => {
                        return self
                            .fail(i, "unsupported escape, only \\\", \\\\ and \\xHH are valid");
                    }
                },
                _ => {
                    out.push(b);
                    i += 1;
                }
            }
        }
        self.pos = i + 1;
        Ok(String::from_utf8(out).unwrap_or_else(|e| {
            let bytes = e.into_bytes();
            let text = String::from_utf8_lossy(&bytes).into_owned();
            self.raw.push((self.index, bytes));
            text
        }))
    }

    fn condition(&mut self) -> Res<Condition> {
        let start = self.pos;
        let negated = self.peek() == Some('!');
        if negated {
            self.pos += 1;
        }
        let word = self.word();
        if word.is_empty() || word.starts_with(|c: char| c.is_ascii_digit()) {
            return self.fail(start, "expected a condition");
        }
        let Some(name) = ConditionName::from_keyword(word) else {
            return self.fail(start, format!("unknown condition {word}"));
        };
        let mut argument = None;
        if self.peek() == Some('(') {
            let inner = self.pos + 1;
            match super::condition::scan_argument(self.src.get(inner..).unwrap_or_default()) {
                Ok(len) => {
                    argument = self.src.get(inner..inner + len);
                    self.pos = inner + len + 1;
                }
                Err((offset, message)) => return self.fail(inner + offset, message),
            }
        }
        match Condition::new(negated, name, argument) {
            Ok(c) => Ok(c),
            Err(e) => self.fail(start, e.0),
        }
    }
}

/// Exactly `digits` hexadecimal digits.
fn hex<T: TryFrom<u32>>(s: &str, digits: usize) -> Option<T> {
    if s.len() != digits || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(s, 16)
        .ok()
        .and_then(|n| T::try_from(n).ok())
}
