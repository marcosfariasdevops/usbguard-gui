//! Property tests for the parsers the root helper (and the app) read untrusted text with (#189): none
//! panics on arbitrary input, and what a printer prints reads back as the same value. `fuzz/` runs the
//! same parsers under cargo-fuzz.

use proptest::prelude::*;
use usbguard_gui_core::apply::Journal;
use usbguard_gui_core::presets::{parse_rules, parse_strict};
use usbguard_gui_core::protect::Configured;
use usbguard_gui_core::rule::{Document, parse_rule, parse_set};
use usbguard_gui_core::store::{self, Settings, State};

const TOKENS: &[&str] = &[
    "allow",
    "block",
    "reject",
    "match",
    "id",
    "hash",
    "parent-hash",
    "serial",
    "name",
    "via-port",
    "with-interface",
    "with-connect-type",
    "label",
    "if",
    "equals",
    "one-of",
    "all-of",
    "none-of",
    "equals-ordered",
    "{",
    "}",
    "\"abc\"",
    "\"a\\\"b\"",
    "1d6b:0002",
    "1d6b:*",
    "*:*",
    "03:01:01",
    "03:*:*",
    "hotplug",
    "# off: ",
    "#",
    "\n",
    " ",
];

/// Text built from the rule grammar's own tokens: far likelier to get past the first word than noise.
fn grammar() -> impl Strategy<Value = String> {
    let word = prop_oneof![
        8 => proptest::sample::select(TOKENS).prop_map(str::to_owned),
        1 => "[ -~]{0,6}",
    ];
    proptest::collection::vec(word, 0..14).prop_map(|words| words.join(" "))
}

/// Arbitrary text, and grammar text, and grammar text with a rule per line.
fn text() -> impl Strategy<Value = String> {
    prop_oneof![
        any::<String>(),
        "\\PC{0,80}",
        grammar(),
        proptest::collection::vec(grammar(), 0..5).prop_map(|lines| lines.join("\n")),
    ]
}

fn rule_line() -> impl Strategy<Value = String> {
    grammar().prop_filter("a rule", |s| parse_rule(s).is_ok())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn parse_rule_never_panics(s in text()) {
        let _ = parse_rule(&s);
    }

    #[test]
    fn parse_rule_round_trips(s in grammar()) {
        if let Ok(rule) = parse_rule(&s) {
            let printed = rule.to_string();
            prop_assert_eq!(parse_rule(&printed), Ok(rule));
        }
    }

    #[test]
    fn parse_set_never_panics(s in text()) {
        let lines: Vec<&str> = s.lines().collect();
        let _ = parse_set(&lines);
    }

    #[test]
    fn parse_strict_never_panics(s in text()) {
        let _ = parse_strict(&s);
    }

    #[test]
    fn parse_rules_never_panics(s in text()) {
        let _ = parse_rules(&s);
    }

    #[test]
    fn document_prints_stably(s in text()) {
        let once = Document::parse(&s).to_string();
        let twice = Document::parse(&once).to_string();
        prop_assert_eq!(once, twice);
    }

    #[test]
    fn store_parse_never_panics(s in prop_oneof![text(), "version = [0-9]{1,3}\\n\\PC{0,60}"]) {
        let _ = store::parse::<Settings>(&s);
        let _ = store::parse::<State>(&s);
    }

    #[test]
    fn journal_parse_never_panics(s in text()) {
        let _ = Journal::parse(&s);
    }

    #[test]
    fn journal_round_trips(
        old in proptest::collection::vec(rule_line(), 0..4),
        target in proptest::collection::vec(rule_line(), 0..4),
    ) {
        let rules = |lines: Vec<String>| lines.iter().map(|l| parse_rule(l).unwrap()).collect::<Vec<_>>();
        let journal = Journal { old: rules(old), target: rules(target) };
        prop_assert_eq!(Journal::parse(&journal.render()), Ok(journal));
    }

    #[test]
    fn journal_parses_near_misses(s in "\\PC{0,40}") {
        let text = format!("{}\n[old]\n{s}\n[target]\n{s}\n", "#");
        let _ = Journal::parse(&text);
    }

    #[test]
    fn protect_config_never_panics(s in prop_oneof![
        text(),
        "(#[ -~]{0,10}\\n|(ImplicitPolicyTarget|InsertedDevicePolicy) ?= ?[a-z]{0,12}\\n|[ -~]{0,12}\\n){0,6}",
    ]) {
        let _ = Configured::parse(&s);
    }
}
