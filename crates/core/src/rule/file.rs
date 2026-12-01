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
    /// Text the model does not understand, kept as written with the reason.
    Unparsed { raw: String, error: ParseError },
}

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
