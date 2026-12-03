//! Rule conditions (`if true`, `if !localtime(8:00-17:00)`, ...) and the checks `USBGuard` makes
//! on their arguments.

use std::fmt;

use super::parse_rule;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ConditionName {
    True,
    False,
    Random,
    Localtime,
    AllowedMatches,
    RuleApplied,
    RuleEvaluated,
}

impl ConditionName {
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::True => "true",
            Self::False => "false",
            Self::Random => "random",
            Self::Localtime => "localtime",
            Self::AllowedMatches => "allowed-matches",
            Self::RuleApplied => "rule-applied",
            Self::RuleEvaluated => "rule-evaluated",
        }
    }

    #[must_use]
    pub fn from_keyword(word: &str) -> Option<Self> {
        [
            Self::True,
            Self::False,
            Self::Random,
            Self::Localtime,
            Self::AllowedMatches,
            Self::RuleApplied,
            Self::RuleEvaluated,
        ]
        .into_iter()
        .find(|c| c.keyword() == word)
    }
}

/// An invalid condition; the text says why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConditionError(pub String);

impl fmt::Display for ConditionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ConditionError {}

fn err<T>(message: &str) -> Result<T, ConditionError> {
    Err(ConditionError(message.to_owned()))
}

/// A condition, possibly negated, with its raw argument (the text between the parentheses,
/// escapes as written).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Condition {
    negated: bool,
    name: ConditionName,
    argument: Option<String>,
}

impl Condition {
    /// Builds a condition, checking the argument the way `USBGuard` does when it loads the rule.
    ///
    /// # Errors
    /// When the argument is missing, unexpected, malformed, or could end the argument early
    /// (an unescaped `)`) or break the line.
    pub fn new(
        negated: bool,
        name: ConditionName,
        argument: Option<&str>,
    ) -> Result<Self, ConditionError> {
        if let Some(arg) = argument {
            if arg.is_empty() {
                return err("empty condition argument");
            }
            let closed = format!("{arg})");
            match scan_argument(&closed) {
                Ok(end) if end == arg.len() => {}
                Ok(_) => return err("unescaped ) in condition argument"),
                Err((_, message)) => return err(&message),
            }
        }
        check_argument(name, argument)?;
        Ok(Self {
            negated,
            name,
            argument: argument.map(str::to_owned),
        })
    }

    #[must_use]
    pub const fn negated(&self) -> bool {
        self.negated
    }

    #[must_use]
    pub const fn name(&self) -> ConditionName {
        self.name
    }

    #[must_use]
    pub fn argument(&self) -> Option<&str> {
        self.argument.as_deref()
    }
}

fn check_argument(name: ConditionName, argument: Option<&str>) -> Result<(), ConditionError> {
    match (name, argument) {
        (ConditionName::True | ConditionName::False, Some(_)) => {
            err("this condition takes no argument")
        }
        (ConditionName::Localtime | ConditionName::AllowedMatches, None) => {
            err("this condition needs an argument")
        }
        // upstream reads the number and does not check its range; it also takes text after the
        // number, which this does not (see "Differences from upstream" in the module)
        (ConditionName::Random, Some(a)) => match a.parse::<f64>() {
            Ok(_) => Ok(()),
            Err(_) => err("random needs a number, the probability of true"),
        },
        (ConditionName::Localtime, Some(a)) => {
            let (begin, end) = a.split_once('-').unwrap_or((a, ""));
            // no end, or an empty one (`08:00-`), is the begin time, as upstream reads it
            let end = if end.is_empty() { begin } else { end };
            match (daytime(begin), daytime(end)) {
                (Some(b), Some(e)) if b <= e => Ok(()),
                (Some(_), Some(_)) => err("invalid time range (begin > end)"),
                _ => err("invalid time, expected HH:MM or HH:MM:SS (or a range of them)"),
            }
        }
        (ConditionName::RuleApplied | ConditionName::RuleEvaluated, Some(a)) => {
            if daytime(a).is_some() || a.bytes().all(|b| b.is_ascii_digit()) {
                Ok(())
            } else {
                err("invalid time, expected HH:MM, HH:MM:SS or seconds")
            }
        }
        (ConditionName::AllowedMatches, Some(a)) => match parse_rule(&format!("allow {a}")) {
            Ok(_) => Ok(()),
            Err(e) => Err(ConditionError(format!("invalid device rule: {e}"))),
        },
        _ => Ok(()),
    }
}

/// `H:M` or `H:M:S` as seconds.
fn daytime(text: &str) -> Option<u32> {
    fn number(part: Option<&str>, max: u32) -> Option<u32> {
        let part = part?;
        if part.is_empty() || part.len() > 2 || !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        part.parse().ok().filter(|n| *n <= max)
    }
    let mut parts = text.split(':');
    let hours = number(parts.next(), 23)?;
    let minutes = number(parts.next(), 59)?;
    let seconds = match parts.next() {
        None => 0,
        some => number(some, 60)?,
    };
    parts
        .next()
        .is_none()
        .then_some(hours * 3600 + minutes * 60 + seconds)
}

/// Scans a condition argument that follows its `(`: returns the byte length of the argument,
/// which is followed by the closing `)`. The error holds a byte offset and a message.
///
/// An argument is a run of characters (no line break) in which a backslash starts `xHH`, a
/// decimal byte (one to three digits), one of `a b f n r t v \ ' )`; the text is kept as written.
pub(super) fn scan_argument(rest: &str) -> Result<usize, (usize, String)> {
    let bytes = rest.as_bytes();
    let mut i = 0;
    while let Some(&b) = bytes.get(i) {
        match b {
            b')' => return Ok(i),
            b'\n' | b'\r' => return Err((i, "line break in condition argument".to_owned())),
            b'\\' => {
                let skip = match bytes.get(i + 1) {
                    Some(b'x')
                        if bytes
                            .get(i + 2..i + 4)
                            .is_some_and(|h| h.iter().all(u8::is_ascii_hexdigit)) =>
                    {
                        3
                    }
                    Some(b'0'..=b'9') => bytes
                        .get(i + 1..)
                        .unwrap_or_default()
                        .iter()
                        .take(3)
                        .take_while(|d| d.is_ascii_digit())
                        .count(),
                    Some(b'a' | b'b' | b'f' | b'n' | b'r' | b't' | b'v' | b'\\' | b'\'' | b')') => {
                        1
                    }
                    _ => {
                        return Err((
                            i,
                            "invalid escape sequence in condition argument".to_owned(),
                        ));
                    }
                };
                i += skip;
            }
            _ => {}
        }
        i += 1;
    }
    Err((0, "unterminated condition argument, expected )".to_owned()))
}
