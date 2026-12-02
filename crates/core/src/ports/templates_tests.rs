use super::PortId;
use super::templates::*;
use crate::daemon::{Device, DeviceHandle, DeviceTarget};
use crate::guard::{Fate, fate};
use crate::rule::{Document, parse_rule};

fn id() -> PortId {
    PortId::from_string("pci0000:00/14.0#1".to_owned())
}

fn via(names: &[&str]) -> Vec<String> {
    names.iter().map(|n| (*n).to_owned()).collect()
}

fn device(handle: u32, rule: &str) -> Device {
    Device {
        handle: DeviceHandle(handle),
        target: DeviceTarget::Allow,
        rule: parse_rule(rule).expect("a device rule"),
        unreadable: None,
    }
}

fn mouse() -> Device {
    device(
        1,
        "allow id 046d:c077 serial \"\" name \"USB Optical Mouse\" hash \"m\" parent-hash \"p\" via-port \"1-1\" with-interface 03:01:02",
    )
}

fn texts(rules: &[crate::rule::Rule]) -> Vec<String> {
    rules.iter().map(ToString::to_string).collect()
}

const LABEL: &str = "label \"usbguard-gui port pci0000:00/14.0#1\"";

#[test]
fn block_everything_names_both_halves_and_carries_the_ports_label() {
    let rules = rules(&Template::BlockAll, &id(), &via(&["1-1", "2-2"]));
    assert_eq!(
        texts(&rules),
        [format!(
            "block via-port one-of {{ \"1-1\" \"2-2\" }} {LABEL}"
        )]
    );
    // a port with one half
    let rules = super::templates::rules(&Template::BlockAll, &id(), &via(&["1-1"]));
    assert_eq!(texts(&rules), [format!("block via-port \"1-1\" {LABEL}")]);
}

#[test]
fn only_the_listed_devices_allows_each_on_this_port_then_blocks_the_rest() {
    let rules = rules(
        &Template::Devices(vec![mouse(), mouse()]),
        &id(),
        &via(&["1-1", "2-2"]),
    );
    assert_eq!(rules.len(), 2);
    let allow = rules[0].to_string();
    assert!(allow.starts_with("allow id 046d:c077"), "{allow}");
    assert!(
        allow.contains("via-port one-of { \"1-1\" \"2-2\" }"),
        "{allow}"
    );
    assert!(!allow.contains("parent-hash"), "{allow}");
    assert!(rules[1].to_string().starts_with("block via-port"));
    // the mouse stays allowed on this port, nothing else is
    let in_port = mouse();
    assert_eq!(fate(&in_port, &rules, DeviceTarget::Allow), Fate::Stays);
    let stick = device(
        2,
        "allow id 1234:5678 name \"Stick\" via-port \"2-2\" with-interface 08:06:50",
    );
    assert_eq!(fate(&stick, &rules, DeviceTarget::Allow), Fate::Lost);
    // a device in another port is not this template's business
    let elsewhere = device(
        3,
        "allow id 1234:5678 name \"Stick\" via-port \"1-4\" with-interface 08:06:50",
    );
    assert_eq!(fate(&elsewhere, &rules, DeviceTarget::Allow), Fate::Stays);
}

#[test]
fn only_a_kind_takes_a_device_only_when_every_interface_is_of_it() {
    let rules = rules(&Template::Kind(Kind::Storage), &id(), &via(&["1-1", "2-2"]));
    assert_eq!(
        rules[0].to_string(),
        format!(
            "allow with-interface match-all {{ 08:*:* }} via-port one-of {{ \"1-1\" \"2-2\" }} {LABEL}"
        )
    );
    let stick = device(
        2,
        "allow id 1234:5678 via-port \"2-2\" with-interface 08:06:50",
    );
    assert_eq!(fate(&stick, &rules, DeviceTarget::Block), Fate::Stays);
    // a stick that is storage and types too
    let bad = device(
        3,
        "allow id 1234:5678 via-port \"2-2\" with-interface { 08:06:50 03:01:01 }",
    );
    assert_eq!(fate(&bad, &rules, DeviceTarget::Allow), Fate::Lost);
    assert!(Kind::Input.warns());
    assert_eq!(Kind::ALL.iter().filter(|k| k.warns()).count(), 1);
    assert_eq!(Kind::from_key("smartCard"), Some(Kind::SmartCard));
}

#[test]
fn the_template_goes_first_and_replaces_the_ports_old_one() {
    let preset = Document::parse("# mine\nallow id 1234:5678\nblock via-port \"1-4\"\n");
    let first = write(
        &preset,
        &id(),
        rules(&Template::BlockAll, &id(), &via(&["1-1", "2-2"])),
    );
    let text = first.to_string();
    assert!(text.starts_with("block via-port one-of"), "{text}");
    assert!(
        text.contains("# mine\nallow id 1234:5678\nblock via-port \"1-4\""),
        "{text}"
    );
    let second = write(
        &first,
        &id(),
        rules(&Template::Kind(Kind::Audio), &id(), &via(&["1-1", "2-2"])),
    );
    assert_eq!(second.rules().count(), 4);
    assert_eq!(
        applied(&second, &id(), &via(&["1-1", "2-2"])).map(|a| (a.template, a.kind)),
        Some(("kind", Some(Kind::Audio)))
    );
    assert_eq!(remove(&second, &id()).to_string(), preset.to_string());
}

#[test]
fn a_disabled_template_rule_is_found_by_regenerate_and_not_counted_by_applied() {
    use crate::rule::Line;
    let names = via(&["1-1", "2-2"]);
    let doc = write(
        &Document::default(),
        &id(),
        rules(&Template::BlockAll, &id(), &names),
    );
    let mut lines = doc.lines.clone();
    let Line::Rule(first) = lines[0].clone() else {
        panic!("a rule");
    };
    lines[0] = Line::Disabled(first);
    let off = Document {
        lines,
        final_newline: true,
    };
    assert_eq!(applied(&off, &id(), &names), None);
    let renamed = regenerate(&off, &id(), &via(&["3-3"]));
    assert!(matches!(renamed.lines[0], Line::Disabled(_)));
    assert!(renamed.to_string().contains("3-3"), "{renamed}");
    assert_eq!(remove(&off, &id()).lines.len(), 0);
}

#[test]
fn a_template_is_told_apart_and_another_ports_is_left_alone() {
    let names = via(&["1-1", "2-2"]);
    let doc = write(
        &Document::default(),
        &id(),
        rules(&Template::BlockAll, &id(), &names),
    );
    let other = PortId::from_string("pci0000:00/14.0#2".to_owned());
    assert_eq!(applied(&doc, &other, &via(&["1-2"])), None);
    let doc = write(
        &doc,
        &other,
        rules(&Template::Devices(vec![mouse()]), &other, &via(&["1-2"])),
    );
    let mine = applied(&doc, &id(), &names).expect("a template");
    assert_eq!(
        (mine.template, mine.devices, mine.stale),
        ("block", 0, false)
    );
    let theirs = applied(&doc, &other, &via(&["1-2"])).expect("a template");
    assert_eq!((theirs.template, theirs.devices), ("devices", 1));
    assert_eq!(remove(&doc, &other).rules().count(), 1);
}

#[test]
fn renumbered_buses_make_a_template_stale_until_it_is_regenerated() {
    let doc = write(
        &Document::default(),
        &id(),
        rules(&Template::Kind(Kind::Input), &id(), &via(&["1-1", "2-2"])),
    );
    let now = via(&["3-2", "4-1"]);
    assert!(applied(&doc, &id(), &now).expect("a template").stale);
    let fixed = regenerate(&doc, &id(), &now);
    let after = applied(&fixed, &id(), &now).expect("a template");
    assert!(!after.stale);
    assert_eq!((after.template, after.kind), ("kind", Some(Kind::Input)));
    assert!(
        fixed
            .to_string()
            .contains("via-port one-of { \"3-2\" \"4-1\" }")
    );
}

#[test]
fn every_template_prints_rules_that_parse_back_and_the_fake_daemon_takes() {
    use crate::daemon::FakeDaemon;
    use crate::daemon::{Daemon, Position};
    let names = via(&["1-1", "2-2"]);
    let mut all = vec![Template::BlockAll, Template::Devices(vec![mouse()])];
    all.extend(Kind::ALL.into_iter().map(Template::Kind));
    let fake = FakeDaemon::new();
    for template in &all {
        for rule in rules(template, &id(), &names) {
            let text = rule.to_string();
            assert_eq!(parse_rule(&text).as_ref(), Ok(&rule), "{text}");
            futures_executor::block_on(fake.append_rule(&rule, Position::Last, false))
                .unwrap_or_else(|e| panic!("{text}: {e:?}"));
        }
    }
    // block everything is one rule; the others an allow and the block
    assert_eq!(fake.rule_file().len(), 1 + 2 + Kind::ALL.len() * 2);
}

#[test]
fn a_choice_from_the_page_writes_regenerates_or_removes() {
    use crate::editor::EditError;
    let names = via(&["1-1", "2-2"]);
    let devices = [mouse()];
    let empty = Document::default();
    let choose = |doc: &Document, choice: &str, handles: &[DeviceHandle]| {
        edited(doc, (&id(), &names, choice, handles), &devices)
    };
    let kind = |doc: &Document| applied(doc, &id(), &names).map(|a| (a.template, a.kind));
    let doc = choose(&empty, "kind:storage", &[]).expect("written");
    assert_eq!(kind(&doc), Some(("kind", Some(Kind::Storage))));
    let doc = choose(&doc, "devices", &[DeviceHandle(1)]).expect("written");
    assert_eq!(kind(&doc), Some(("devices", None)));
    assert_eq!(
        choose(&doc, "devices", &[DeviceHandle(9)]),
        Err(EditError::Gone)
    );
    assert_eq!(choose(&doc, "kind:teapot", &[]), Err(EditError::NotFound));
    let doc = choose(&doc, "block", &[]).expect("written");
    assert_eq!(kind(&doc), Some(("block", None)));
    assert_eq!(
        choose(&doc, "remove", &[]).map(|d| d.rules().count()),
        Ok(0)
    );
}
