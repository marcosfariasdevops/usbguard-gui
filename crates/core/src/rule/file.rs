//! A rule file as a sequence of lines.

use std::fmt;

use super::{ParseError, Rule, parse_rule};

/// One line of a rule file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    /// Empty or only blanks; the text is kept.
    Blank(String),
    /// A line whose first non-blank character is `#`, kept as written.
    Comment(String),
    /// A rule, printed in canonical form.
    Rule(Rule),
    /// A disabled rule: kept in its place, not part of the policy. Printed as the
    /// comment [`DISABLED_MARKER`] followed by the rule; [`Document::parse_marked`] reads it back.
    Disabled(Rule),
    /// Text the model does not understand, kept as written with the reason.
    Unparsed { raw: String, error: ParseError },
}

/// What a disabled rule is printed after, in rule text (the text view and an export): a comment to
/// `USBGuard`, so a file that holds one is still a rule file. A preset file stores it apart (ADR 0021).
pub const DISABLED_MARKER: &str = "# off: ";

impl Line {
    fn parse(raw: &str, number: usize) -> Self {
        let trimmed = raw.trim_matches([' ', '\t']);
        if trimmed.is_empty() {
            Self::Blank(raw.to_owned())
        } else if trimmed.starts_with('#') {
            Self::Comment(raw.to_owned())
        } else {
            match parse_rule(raw) {
                Ok(rule) => Self::Rule(rule),
                Err(mut error) => {
                    error.line = number;
                    Self::Unparsed {
                        raw: raw.to_owned(),
                        error,
                    }
                }
            }
        }
    }
}

impl fmt::Display for Line {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Blank(raw) | Self::Comment(raw) | Self::Unparsed { raw, .. } => f.write_str(raw),
            Self::Rule(rule) => rule.fmt(f),
            Self::Disabled(rule) => write!(f, "{DISABLED_MARKER}{rule}"),
        }
    }
}

/// A rule file: its lines and whether the last one ends with a newline.
///
/// Printing gives back every blank, comment and unparsed line byte for byte; rules come out in
/// canonical form.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Document {
    pub lines: Vec<Line>,
    pub final_newline: bool,
}

impl Document {
    /// Parses a whole file; never fails (see [`Line::Unparsed`]).
    #[must_use]
    pub fn parse(text: &str) -> Self {
        let final_newline = text.ends_with('\n');
        let body = text.strip_suffix('\n').unwrap_or(text);
        let lines = if text.is_empty() {
            Vec::new()
        } else {
            body.split('\n')
                .enumerate()
                .map(|(i, raw)| Line::parse(raw, i + 1))
                .collect()
        };
        Self {
            lines,
            final_newline,
        }
    }

    /// As [`Document::parse`], and a comment that is [`DISABLED_MARKER`] and a rule is a
    /// [`Line::Disabled`]. For the text of a preset: the text view, an import, a stored preset.
    #[must_use]
    pub fn parse_marked(text: &str) -> Self {
        let mut document = Self::parse(text);
        for line in &mut document.lines {
            if let Line::Comment(raw) = line
                && let Some(rest) = raw.strip_prefix(DISABLED_MARKER)
                && let Ok(rule) = parse_rule(rest)
            {
                *line = Line::Disabled(rule);
            }
        }
        document
    }

    /// The rules and the disabled rules, in order, each with whether it is disabled.
    pub fn entries(&self) -> impl Iterator<Item = (&Rule, bool)> {
        self.lines.iter().filter_map(|l| match l {
            Line::Rule(r) => Some((r, false)),
            Line::Disabled(r) => Some((r, true)),
            _ => None,
        })
    }

    /// How many rules are disabled.
    #[must_use]
    pub fn disabled_count(&self) -> usize {
        self.lines
            .iter()
            .filter(|l| matches!(l, Line::Disabled(_)))
            .count()
    }

    /// The document without its disabled rules, and them with the place each had among all the
    /// lines: what a preset file stores. [`Document::with_disabled`] puts them back.
    #[must_use]
    pub fn split_disabled(&self) -> (Self, Vec<(usize, Rule)>) {
        let mut enabled = Self {
            lines: Vec::new(),
            final_newline: self.final_newline,
        };
        let mut disabled = Vec::new();
        for (at, line) in self.lines.iter().enumerate() {
            match line {
                Line::Disabled(rule) => disabled.push((at, rule.clone())),
                other => enabled.lines.push(other.clone()),
            }
        }
        if enabled.lines.is_empty() {
            enabled.final_newline = false;
        }
        (enabled, disabled)
    }

    /// Inserts disabled rules at the places [`Document::split_disabled`] gave (past the end: last).
    #[must_use]
    pub fn with_disabled(mut self, mut disabled: Vec<(usize, Rule)>) -> Self {
        if self.lines.is_empty() && !disabled.is_empty() {
            self.final_newline = true;
        }
        disabled.sort_by_key(|(at, _)| *at);
        let mut base = std::mem::take(&mut self.lines).into_iter();
        let mut disabled = disabled.into_iter().peekable();
        let mut merged = Vec::with_capacity(base.len() + disabled.len());
        loop {
            let next = if disabled.peek().is_some_and(|(at, _)| *at <= merged.len()) {
                disabled.next().map(|(_, rule)| Line::Disabled(rule))
            } else {
                base.next()
                    .or_else(|| disabled.next().map(|(_, rule)| Line::Disabled(rule)))
            };
            match next {
                Some(line) => merged.push(line),
                None => break,
            }
        }
        self.lines = merged;
        self
    }

    /// The rules, in order.
    pub fn rules(&self) -> impl Iterator<Item = &Rule> {
        self.lines.iter().filter_map(|l| match l {
            Line::Rule(r) => Some(r),
            _ => None,
        })
    }

    /// The lines the model did not understand.
    pub fn unparsed(&self) -> impl Iterator<Item = (&str, &ParseError)> {
        self.lines.iter().filter_map(|l| match l {
            Line::Unparsed { raw, error } => Some((raw.as_str(), error)),
            _ => None,
        })
    }
}

impl fmt::Display for Document {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, line) in self.lines.iter().enumerate() {
            if i > 0 {
                f.write_str("\n")?;
            }
            line.fmt(f)?;
        }
        if self.final_newline {
            f.write_str("\n")?;
        }
        Ok(())
    }
}
