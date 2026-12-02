use super::*;

fn rule(text: &str) -> Rule {
    parse_rule(text).unwrap_or_else(|e| panic!("{text}: {e}"))
}

fn canonical(text: &str) -> String {
    rule(text).to_string()
}

fn err(text: &str) -> ParseError {
    parse_rule(text).expect_err(text)
}

#[test]
fn targets() {
    for t in ["allow", "block", "reject", "match", "device"] {
        assert_eq!(canonical(t), t);
    }
    assert_eq!(rule("block").target(), Target::Block);
}

#[test]
fn positional_id_becomes_an_id_attribute() {
    assert_eq!(
        canonical("allow 17ef:6016 name \"x\""),
        "allow id 17ef:6016 name \"x\""
    );
    assert_eq!(canonical("allow *:*"), "allow id *:*");
    assert_eq!(canonical("allow 1234:*"), "allow id 1234:*");
}

// The daemon keeps an id as text and compares it as text (#127).
#[test]
fn an_id_is_kept_as_written_case_included() {
    for text in [
        "allow id 046D:C31C",
        "allow id 046D:*",
        "allow id 046d:C31c",
        "allow id one-of { 046D:C31C 046d:c31c }",
    ] {
        assert_eq!(canonical(text), text);
        assert_eq!(canonical(&canonical(text)), text, "a fixed point");
    }
    assert_eq!(canonical("allow 17EF:6016"), "allow id 17EF:6016");
    assert_ne!(rule("allow id 046D:C31C"), rule("allow id 046d:c31c"));
    assert_ne!(rule("allow id 046D:*"), rule("allow id 046d:*"));
}

#[test]
fn an_id_from_numbers_is_in_lower_case() {
    let id = DeviceId::exact(0x046D, 0xC31C);
    assert_eq!(id.to_string(), "046d:c31c");
    assert!(id.is_lower_case());
    assert_eq!(IdPart::new(0x00AB).as_str(), "00ab");
    let written = IdPart::parse("00AB").expect("four hexadecimal digits");
    assert_eq!((written.as_str(), written.value()), ("00AB", 0x00ab));
    assert!(!written.is_lower_case());
    assert_ne!(written, IdPart::new(0x00ab));
    assert_eq!(IdPart::parse("0ab"), None);
    assert_eq!(IdPart::parse("00ag"), None);
    assert!(DeviceId::Any.is_lower_case());
    let Some(Attribute::Id(ids)) = rule("allow id 046d:C31C")
        .attribute(AttributeKind::Id)
        .cloned()
    else {
        panic!("the rule has an id");
    };
    assert!(!ids.values()[0].is_lower_case());
}

// #129: the daemon lists a rule's attributes in its own order and keeps no comment
#[test]
fn rules_are_compared_as_the_daemon_keeps_them() {
    let written = rule("allow with-interface 03:*:* id 046d:*  # mice");
    let listed = rule("allow id 046d:* with-interface 03:*:*");
    assert_ne!(written, listed, "== compares what was written");
    assert!(written.same_as(&listed));
    assert_eq!(written.key(), "allow id 046d:* with-interface 03:*:*");
    assert_eq!(written.as_listed(), listed);
    assert_eq!(
        written.to_string(),
        "allow with-interface 03:*:* id 046d:* # mice",
        "the rule itself stays as written"
    );
    let every = rule(
        "block label \"l\" with-connect-type \"hotplug\" if true with-interface 03:*:* via-port \"1-1\" parent-hash \"p\" hash \"h\" name \"n\" serial \"s\" id 1234:5678 # c",
    );
    assert_eq!(
        every.key(),
        "block id 1234:5678 serial \"s\" name \"n\" hash \"h\" parent-hash \"p\" via-port \"1-1\" with-interface 03:*:* if true with-connect-type \"hotplug\" label \"l\""
    );
    // what a rule says still counts: the target, the values, their operator and their order
    let differs = |a: &str, b: &str| !rule(a).same_as(&rule(b));
    assert!(differs("allow id 046d:*", "block id 046d:*"));
    assert!(differs("allow id 046d:*", "allow id 046d:c31c"));
    assert!(differs("allow id 046d:c31c", "allow id 046D:C31C"));
    assert!(differs(
        "allow with-interface equals-ordered { 03:01:01 03:01:02 }",
        "allow with-interface equals-ordered { 03:01:02 03:01:01 }"
    ));
    assert!(differs(
        "allow with-interface one-of { 03:01:01 03:01:02 }",
        "allow with-interface all-of { 03:01:01 03:01:02 }"
    ));
    // bytes that are not UTF-8 are part of the key
    let raw = rule(r#"allow name "\xff" id 1234:5678"#);
    assert_eq!(raw.key(), r#"allow id 1234:5678 name "\xff""#);
    assert!(!raw.same_as(&rule(r#"allow id 1234:5678 name "\xfe""#)));
    let (a, b) = (rule("allow id 1111:1111 # a"), rule("block"));
    assert!(same_rules([&a, &b], [&rule("allow id 1111:1111"), &b]));
    assert!(
        !same_rules([&a, &b], [&b, &a]),
        "the order of the rules counts"
    );
    assert!(!same_rules([&a], [&a, &b]));
}

#[test]
fn attributes_keep_their_order() {
    let text = "allow serial \"s\" id 1234:5678 label \"l\" name \"n\" hash \"h\" parent-hash \"p\" via-port \"1-1\" with-connect-type \"hotplug\" with-interface 03:*:* if true";
    assert_eq!(canonical(text), text);
}

#[test]
fn set_operators_and_default_operator() {
    for op in ["all-of", "one-of", "none-of", "equals-ordered", "match-all"] {
        let text = format!("allow name {op} {{ \"a\" \"b\" }}");
        assert_eq!(canonical(&text), text);
        let single = format!("allow name {op} {{ \"a\" }}");
        assert_eq!(canonical(&single), single);
    }
    assert_eq!(canonical("allow name equals { \"a\" }"), "allow name \"a\"");
    assert_eq!(
        canonical("allow name { \"a\" \"b\" }"),
        "allow name { \"a\" \"b\" }"
    );
    assert_eq!(
        canonical("allow name equals { \"a\" \"b\" }"),
        "allow name { \"a\" \"b\" }"
    );
    assert_eq!(
        canonical("allow name {\"a\"   \"b\"}"),
        "allow name { \"a\" \"b\" }"
    );
}

#[test]
fn conditions() {
    let text = "allow if !localtime(8:00-17:00.30) ";
    assert!(parse_rule(text).is_err());
    assert_eq!(
        canonical(
            "allow if one-of { true !false random random(0.25) localtime(1:00) !localtime(08:00-17:30) rule-applied rule-applied(1:00:10) rule-evaluated(300) allowed-matches(name \"x\") }"
        ),
        "allow if one-of { true !false random random(0.25) localtime(1:00) !localtime(08:00-17:30) rule-applied rule-applied(1:00:10) rule-evaluated(300) allowed-matches(name \"x\") }"
    );
    let r = rule("allow if !allowed-matches(id 1234:5678)");
    let Some(Attribute::If(m)) = r.attribute(AttributeKind::If) else {
        panic!()
    };
    let c = &m.values()[0];
    assert!(c.negated());
    assert_eq!(c.name(), ConditionName::AllowedMatches);
    assert_eq!(c.argument(), Some("id 1234:5678"));
}

#[test]
fn comments() {
    assert_eq!(
        canonical("allow id 1234:5678 # a \"comment\""),
        "allow id 1234:5678 # a \"comment\""
    );
    assert_eq!(canonical("allow#x"), "allow #x");
    assert_eq!(canonical("allow   "), "allow");
    assert_eq!(rule("block # hi").comment(), Some(" hi"));
    assert!(parse_rule("# only a comment").is_err());
    assert!(parse_rule("").is_err());
}

#[test]
fn strings_are_decoded_and_escaped() {
    let r = rule(r#"allow name "a\"b\\c\x41\xc3\xa9""#);
    let Some(Attribute::Name(m)) = r.attribute(AttributeKind::Name) else {
        panic!()
    };
    assert_eq!(m.values()[0], "a\"b\\cAé");
    assert_eq!(r.to_string(), r#"allow name "a\"b\\cA\xc3\xa9""#);
    assert_eq!(rule(&r.to_string()), r);
    // A raw non-ASCII character is accepted and printed as the bytes USBGuard would print.
    assert_eq!(canonical("allow name \"é\""), r#"allow name "\xc3\xa9""#);
}

#[test]
fn quoting() {
    assert_eq!(quote_string("a b"), "\"a b\"");
    assert_eq!(quote_string("\"\\\n\t\u{7f}"), r#""\"\\\x0a\x09\x7f""#);
}

#[test]
fn unsupported_escapes_are_rejected_like_upstream() {
    for text in [
        r#"allow name "a\nb""#,
        r#"allow name "a\0""#,
        r#"allow name "\x4""#,
        r#"allow name "\xzz""#,
    ] {
        assert!(parse_rule(text).is_err(), "{text}");
    }
}

// A device reports any bytes as its name or serial, and the daemon lists them (#128).
#[test]
fn a_string_that_is_not_utf8_reads_lossily_and_prints_back_unchanged() {
    let text = r#"block id 1234:5678 serial "\xff" name { "ok" "a\xfe\xffb" } hash "h""#;
    let r = rule(text);
    let Some(Attribute::Name(names)) = r.attribute(AttributeKind::Name) else {
        panic!("no name");
    };
    assert_eq!(names.values(), ["ok", "a\u{fffd}\u{fffd}b"]);
    let Some(Attribute::Serial(serial)) = r.attribute(AttributeKind::Serial) else {
        panic!("no serial");
    };
    assert_eq!(serial.values(), ["\u{fffd}"]);
    assert_eq!(r.to_string(), text);
    assert_eq!(rule(&r.to_string()), r);
    assert_ne!(r, rule(&text.replace("\\xfe", "\\xfd")), "other bytes");

    // the bytes go with their attribute
    let mut without = r.clone();
    without.remove_attribute(AttributeKind::Name);
    assert_eq!(
        without.to_string(),
        r#"block id 1234:5678 serial "\xff" hash "h""#
    );
    // on its own an attribute has only its text
    assert_eq!(
        r.attribute(AttributeKind::Serial).unwrap().to_string(),
        r#"serial "\xef\xbf\xbd""#
    );
}

#[test]
fn conditions_are_read_as_upstream_reads_them() {
    // an empty end is the begin time; the probability is not range-checked
    for text in [
        "allow if localtime(08:00-)",
        "allow if !localtime(8:00:30-)",
        "allow if random(2)",
        "allow if random(-0.5)",
    ] {
        assert_eq!(canonical(text), text);
    }
    for text in [
        "allow if localtime(-08:00)",
        "allow if localtime(-)",
        "allow if localtime(09:00-08:00)",
        "allow if random(often)",
    ] {
        assert!(parse_rule(text).is_err(), "{text}");
    }
}

#[test]
fn duplicate_attributes_are_rejected() {
    for text in [
        "allow name \"a\" name \"b\"",
        "allow 1234:1234 id 1234:1234",
        "allow label \"a\" label \"b\"",
        "allow if true if false",
    ] {
        assert!(err(text).message.contains("already defined"), "{text}");
    }
}

#[test]
fn errors_name_line_column_and_token() {
    let e = err("allow id 1234:12");
    assert_eq!((e.line, e.column, e.token.as_str()), (1, 10, "1234:12"));
    assert_eq!(
        e.to_string(),
        format!("line 1, column 10: {} (at `1234:12`)", e.message)
    );

    let e = err("allow name \"a\" frobnicate \"x\"");
    assert_eq!((e.column, e.token.as_str()), (16, "frobnicate"));
    assert!(e.message.contains("unknown attribute"));

    let e = err("allow name");
    assert_eq!(e.column, 11);
    assert_eq!(e.token, "");
    assert!(e.to_string().ends_with("(at the end of the line)"));

    let e = err("allow name \"abc");
    assert_eq!((e.column, e.token.as_str()), (12, "\"abc"));

    let e = err("alloww");
    assert_eq!((e.column, e.token.as_str()), (1, "alloww"));

    // Columns count characters, not bytes.
    let e = err("allow name \"é\" bogus");
    assert_eq!((e.column, e.token.as_str()), (16, "bogus"));

    let e = err("allow if bogus");
    assert_eq!((e.column, e.token.as_str()), (10, "bogus"));
}

#[test]
fn a_rule_is_one_line() {
    assert!(err("allow\nblock").message.contains("single line"));
}

#[test]
fn interface_wildcards() {
    assert!(parse_rule("allow with-interface 12:*:34").is_err());
    assert_eq!(
        canonical("allow with-interface { AA:Bb:*  0c:*:* 01:02:03 }"),
        "allow with-interface { aa:bb:* 0c:*:* 01:02:03 }"
    );
}

#[test]
fn device_id_wildcards() {
    assert!(parse_rule("allow id *:1234").is_err());
    assert!(parse_rule("allow *:1234").is_err());
    assert!(parse_rule("allow id 123:1234").is_err());
    assert!(parse_rule("allow id 1234:12345").is_err());
    assert!(parse_rule("allow id +123:1234").is_err());
}

// Device-supplied text must never be able to add a clause, a rule or a comment.
#[test]
fn injection_through_a_device_string_is_impossible() {
    let evil = [
        "x\" allow",
        "x\" name \"y",
        "x\\",
        "x\\\" allow id *:*",
        "x\nallow id *:*",
        "x\r\nblock",
        "x # comment",
        "x } allow",
        "\u{0}\u{7f}\u{2028}",
        "\"\"\"",
    ];
    for text in evil {
        let mut r = Rule::new(Target::Block);
        r.push_attribute(Attribute::Name(Multi::one(text.to_owned())))
            .unwrap();
        r.push_attribute(Attribute::Serial(
            Multi::new(SetOp::OneOf, vec![text.to_owned(), "ok".to_owned()]).unwrap(),
        ))
        .unwrap();
        r.push_attribute(Attribute::Id(Multi::one(DeviceId::Any)))
            .unwrap();
        let printed = r.to_string();
        assert!(!printed.contains(['\n', '\r']), "{printed}");
        assert_eq!(rule(&printed), r, "{printed}");
        assert_eq!(r.attributes().len(), 3);
    }
}

#[test]
fn injection_through_the_parser_round_trip() {
    let r = rule(r#"allow name "x\" allow id *:*" serial "\x22 \x0a \x23""#);
    assert_eq!(r.attributes().len(), 2);
    assert_eq!(rule(&r.to_string()), r);
    assert!(!r.to_string().contains('\n'));
}

#[test]
fn comments_and_conditions_cannot_carry_line_breaks_or_early_closers() {
    let mut r = Rule::new(Target::Allow);
    assert_eq!(r.set_comment(Some("a\nblock")), Err(InvalidComment));
    assert_eq!(r.set_comment(Some("a\rblock")), Err(InvalidComment));
    assert!(r.set_comment(Some(" fine")).is_ok());
    assert!(
        Condition::new(
            false,
            ConditionName::AllowedMatches,
            Some("name \"a\") if true (")
        )
        .is_err()
    );
    assert!(Condition::new(false, ConditionName::AllowedMatches, Some("name \"a\"\n")).is_err());
    assert!(Condition::new(false, ConditionName::Localtime, Some("1:00")).is_ok());
    assert!(Condition::new(false, ConditionName::True, Some("x")).is_err());
}

#[test]
fn duplicate_push_is_refused() {
    let mut r = Rule::new(Target::Allow);
    r.push_attribute(Attribute::Name(Multi::one("a".into())))
        .unwrap();
    assert_eq!(
        r.push_attribute(Attribute::Name(Multi::one("b".into()))),
        Err(DuplicateAttribute(AttributeKind::Name))
    );
    assert!(r.remove_attribute(AttributeKind::Name).is_some());
    assert!(Multi::<u8>::new(SetOp::AllOf, vec![]).is_none());
}

#[test]
fn document_keeps_everything() {
    let text = "# header\n\n  \t\nallow  id 1234:5678   # c\n  allow indented\nbogus line\nblock name \"a\\n\"\n\treject\n# end";
    let d = Document::parse(text);
    assert_eq!(d.lines.len(), 9);
    assert!(matches!(d.lines[0], Line::Comment(_)));
    assert!(matches!(d.lines[1], Line::Blank(_)));
    assert!(matches!(d.lines[2], Line::Blank(_)));
    assert!(matches!(d.lines[3], Line::Rule(_)));
    assert!(matches!(d.lines[4], Line::Unparsed { .. }));
    assert!(matches!(d.lines[8], Line::Comment(_)));
    assert_eq!(d.rules().count(), 1);
    let bad: Vec<_> = d
        .unparsed()
        .map(|(raw, e)| (raw.to_owned(), e.line))
        .collect();
    assert_eq!(
        bad,
        [
            ("  allow indented".to_owned(), 5),
            ("bogus line".to_owned(), 6),
            ("block name \"a\\n\"".to_owned(), 7),
            ("\treject".to_owned(), 8),
        ]
    );
    let printed = d.to_string();
    assert_eq!(
        printed,
        "# header\n\n  \t\nallow id 1234:5678 # c\n  allow indented\nbogus line\nblock name \"a\\n\"\n\treject\n# end"
    );
    assert_eq!(Document::parse(&printed).to_string(), printed);
}

#[test]
fn document_trailing_newline() {
    for text in ["", "\n", "allow\n", "allow", "\n\n", "# a\nallow\n"] {
        let d = Document::parse(text);
        assert_eq!(d.to_string(), text, "{text:?}");
    }
    assert_eq!(Document::parse("").lines.len(), 0);
    assert_eq!(Document::parse("\n").lines.len(), 1);
}

#[test]
fn crlf_lines_stay_unparsed() {
    let d = Document::parse("allow\r\nblock\r\n");
    assert_eq!(d.unparsed().count(), 2);
    assert_eq!(d.to_string(), "allow\r\nblock\r\n");
}

#[test]
fn a_rule_set_parses_line_by_line_and_names_the_first_bad_line() {
    let set = parse_set(&["allow id 1d6b:0002", "block"]).unwrap();
    assert_eq!(set.len(), 2);
    for bad in [
        &["allow", "allow id"][..],
        &["allow", ""],
        &["allow", "# a comment"],
    ] {
        match parse_set(bad) {
            Err(SetError::Unparsed { line, .. }) => assert_eq!(line, 2, "{bad:?}"),
            other => panic!("{bad:?}: {other:?}"),
        }
    }
}

#[test]
fn a_rule_set_over_the_caps_is_refused_before_parsing() {
    let many = vec!["allow"; SET_MAX_RULES];
    assert_eq!(parse_set(&many).map(|s| s.len()), Ok(SET_MAX_RULES));
    let too_many = vec!["not a rule"; SET_MAX_RULES + 1];
    assert_eq!(parse_set(&too_many), Err(SetError::TooLarge));
    let long = format!("allow label \"{}\"", "x".repeat(SET_MAX_BYTES));
    assert_eq!(parse_set(&[long]), Err(SetError::TooLarge));
}
