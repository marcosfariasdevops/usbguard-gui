//! `USBGuard`'s own rule test sets (`tests/data`, see NOTICE there) against the parser.

#![expect(
    clippy::string_slice,
    clippy::expect_used,
    reason = "an integration test over fixed, ASCII data: a panic is a failed test"
)]

use usbguard_gui_core::rule::{Document, Line, parse_rule};

const GOOD: &str = include_str!("data/test-rules.good");
const BAD: &str = include_str!("data/test-rules.bad");
const FILE: &str = include_str!("data/test-rules.file");

const OPERATORS: [&str; 4] = ["all-of ", "one-of ", "none-of ", "equals-ordered "];

/// What a canonical rule may differ in from upstream's spelling: blanks, the case of the
/// hexadecimal digits in ids and interface types (printed in lower case), and a single value in
/// braces without an operator (printed bare).
fn fold(text: &str) -> String {
    let mut out = String::new();
    let mut open: Vec<(usize, usize)> = Vec::new();
    let mut in_string = false;
    let mut escaped = false;
    let mut blank = false;
    for c in text.trim_end().chars() {
        if in_string {
            out.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_string = false;
            }
        } else if c == ' ' || c == '\t' {
            blank = true;
        } else {
            if blank && !out.is_empty() {
                out.push(' ');
            }
            if let Some(top) = open.last_mut()
                && (blank || out.ends_with('{'))
                && !matches!(c, '{' | '}')
            {
                top.1 += 1;
            }
            blank = false;
            in_string = c == '"';
            out.push(c.to_ascii_lowercase());
            if c == '{' {
                open.push((out.len() - 1, 0));
            } else if c == '}' {
                let (at, tokens) = open.pop().expect("balanced braces");
                // The default operator is not printed.
                let explicit_default = out[..at].ends_with(" equals ");
                let mut start = at;
                if explicit_default {
                    start -= "equals ".len();
                    let inner = out[at..].to_owned();
                    out.truncate(start);
                    out.push_str(&inner);
                }
                let bare = tokens == 1
                    && (explicit_default
                        || !(OPERATORS.iter().any(|op| out[..start].ends_with(op))
                            || out[..start].ends_with("match-all ")));
                if bare {
                    let inner = out[start + 2..out.len() - 2].to_owned();
                    out.truncate(start);
                    out.push_str(&inner);
                }
            }
        }
    }
    out
}

fn lines(text: &str) -> impl Iterator<Item = (usize, &str)> {
    text.lines()
        .enumerate()
        .map(|(i, l)| (i + 1, l.trim()))
        .filter(|(_, l)| !l.is_empty())
}

#[test]
fn every_good_rule_round_trips_to_its_canonical_form() {
    let mut count = 0;
    for (n, line) in lines(GOOD) {
        if line.starts_with('#') {
            // Upstream's parser takes a comment-only line as an empty rule; here it is a
            // [Line::Comment] in a document and not a rule.
            assert!(parse_rule(line).is_err());
            continue;
        }
        let rule = parse_rule(line).unwrap_or_else(|e| panic!("good line {n} {line}: {e}"));
        let printed = rule.to_string();
        let again =
            parse_rule(&printed).unwrap_or_else(|e| panic!("good line {n} printed {printed}: {e}"));
        assert_eq!(again, rule, "line {n}");
        assert_eq!(again.to_string(), printed, "line {n}");
        assert_eq!(fold(&printed), fold(line), "line {n}");
        count += 1;
    }
    assert!(count > 500, "only {count} good rules");
}

#[test]
fn good_rules_that_are_already_canonical_print_byte_for_byte() {
    let same = lines(GOOD)
        .filter(|(_, l)| parse_rule(l).is_ok_and(|r| r.to_string() == *l))
        .count();
    assert!(same > 100, "only {same} rules print unchanged");
}

#[test]
fn every_bad_rule_is_rejected_with_a_position() {
    let mut count = 0;
    for (n, line) in lines(BAD) {
        let e = parse_rule(line).expect_err(line);
        assert_eq!(e.line, 1, "bad line {n}");
        assert!(
            e.column >= 1 && e.column <= line.chars().count() + 1,
            "bad line {n}: {e}"
        );
        assert_ne!(e.message, "");
        count += 1;
    }
    assert!(count > 50, "only {count} bad rules");
}

#[test]
fn bad_rules_stay_verbatim_in_a_document() {
    let doc = Document::parse(BAD);
    assert_eq!(doc.to_string(), BAD);
    for line in &doc.lines {
        assert!(!matches!(line, Line::Rule(_)), "{line}");
    }
    assert_eq!(doc.unparsed().count(), lines(BAD).count());
}

#[test]
fn the_rule_file_parses_as_lines() {
    let doc = Document::parse(FILE);
    assert_eq!(doc.rules().count(), 2);
    assert_eq!(doc.unparsed().count(), 0);
    let printed = doc.to_string();
    for (original, printed) in FILE.lines().zip(printed.lines()) {
        if original.starts_with("reject") {
            assert_eq!(fold(printed), fold(original));
        } else {
            assert_eq!(printed, original);
        }
    }
    assert_eq!(Document::parse(&printed).to_string(), printed);
}

#[test]
fn good_rules_in_one_document_all_parse() {
    let doc = Document::parse(GOOD);
    assert_eq!(doc.unparsed().count(), 0);
    let others = doc
        .lines
        .iter()
        .filter(|l| !matches!(l, Line::Rule(_)))
        .count();
    assert_eq!(doc.rules().count() + others, GOOD.lines().count());
}
