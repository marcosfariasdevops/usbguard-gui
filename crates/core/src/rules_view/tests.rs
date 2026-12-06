use futures_executor::block_on;

use super::*;
use crate::daemon::{
    Call, Daemon, Device, Error, Failure, FakeDaemon, PluggedDevice, RuleId, RuleLine,
};
use crate::devices::{Change, Kind, UsbIds};
use crate::guard::Certainty;
use crate::rule::{Rule, parse_rule};
use crate::rules_view::row::TEXT_LIMIT;

const IDS: &str = "046d  Logitech, Inc.\n\tc31c  Keyboard K120\n";

fn rule(text: &str) -> Rule {
    parse_rule(text).unwrap()
}

fn line(id: u32, text: &str) -> RuleLine {
    RuleLine {
        id: RuleId(id),
        text: text.to_owned(),
        rule: parse_rule(text),
    }
}

fn row(text: &str) -> Row {
    Row::new(&line(1, text), &UsbIds::parse(IDS))
}

fn lines(daemon: &FakeDaemon) -> Vec<RuleLine> {
    block_on(daemon.list_rule_lines(None)).unwrap()
}

fn devices(daemon: &FakeDaemon) -> Vec<Device> {
    block_on(daemon.list_devices(&rule("match"))).unwrap()
}

fn remove(daemon: &FakeDaemon, at: usize, confirmed: bool) -> RemoveOutcome {
    let listed = lines(daemon);
    let removal = Removal {
        ticket: 1,
        id: listed[at].id,
        text: listed[at].text.clone(),
        confirmed,
    };
    block_on(perform_removal(daemon, &devices(daemon), &removal, 0))
}

mod describing {
    use super::*;

    #[test]
    fn a_rule_for_one_unit_says_so_and_names_its_maker() {
        let r = row(
            "allow id 046d:c31c serial \"A1\" name \"Keyboard\" hash \"h\" via-port \"1-2\" with-interface 03:01:01",
        );
        assert_eq!(r.target_key(), "allow");
        assert_eq!(r.reach, Reach::ThisUnit);
        assert_eq!(r.reach.key(), "thisUnit");
        assert_eq!(
            (r.name.as_str(), r.device_id.as_str()),
            ("Keyboard", "046d:c31c")
        );
        assert_eq!(
            (r.vendor.as_str(), r.product.as_str()),
            ("Logitech, Inc.", "Keyboard K120")
        );
        assert_eq!(r.port, "1-2");
        assert_eq!(r.kinds, [Kind::Keyboard]);
        assert!(r.readable() && r.problem.is_empty() && !r.conditional);
        assert_eq!(r.label(), "Keyboard");
    }

    #[test]
    fn a_line_is_named_by_the_device_else_by_the_rule() {
        assert_eq!(
            row("allow id 046d:c31c name \"Keyboard\"").line_label(),
            "Keyboard"
        );
        assert_eq!(row("allow id 046d:c31c").line_label(), "046d:c31c");
        assert_eq!(row("allow").line_label(), "allow");
    }

    #[test]
    fn a_rule_names_a_port_when_one_of_its_ports_is() {
        let r = row("allow via-port { \"1-1\" \"2-1\" }");
        assert_eq!(r.port, "1-1, 2-1");
        assert!(r.names_port("1-1"));
        assert!(r.names_port("9-9, 2-1"));
        assert!(!r.names_port("9-9"));
        assert!(!r.names_port(""));
        assert!(!row("allow").names_port("1-1"));
    }

    #[test]
    fn a_rule_naming_1_10_does_not_name_1_1() {
        let r = row("allow via-port \"1-10\"");
        assert!(!r.names_port("1-1"));
        assert!(r.names_port("1-10"));
        assert!(!r.names_port("1-1x"));
    }

    #[test]
    fn without_a_serial_it_is_any_device_of_the_model() {
        let r = row("allow id 046d:c31c name \"Keyboard\"");
        assert_eq!(r.reach, Reach::AnyOfModel);
        assert_eq!(row("block id 046d:c31c").reach, Reach::AnyOfModel);
    }

    #[test]
    fn an_empty_serial_or_a_hash_alone_does_not_make_a_unit() {
        // as the daemon writes the rule of a device with no serial
        let r = row("allow id 046d:c077 serial \"\" hash \"x\"");
        assert_eq!((r.reach, r.reach.key()), (Reach::AnyOfModel, "anyOfModel"));
        assert_eq!(
            row("allow id 046d:c077 hash \"x\"").reach,
            Reach::AnyOfModel
        );
        assert_eq!(row("allow hash \"x\"").reach, Reach::Narrowed);
        assert_eq!(row("allow serial \"\"").reach, Reach::Narrowed);
        assert_eq!(
            row("allow id 046d:c077 serial \"A1\" hash \"x\"").reach,
            Reach::ThisUnit
        );
    }

    #[test]
    fn a_rule_nothing_narrows_matches_every_device() {
        let r = row("block");
        assert_eq!((r.reach, r.target_key()), (Reach::EveryDevice, "block"));
        let r = row("reject if true");
        assert_eq!(r.reach, Reach::EveryDevice);
        assert!(r.conditional);
        assert_eq!(row("allow label \"x\"").reach, Reach::EveryDevice);
    }

    #[test]
    fn a_vendor_a_port_or_an_interface_alone_narrows_without_naming_a_model() {
        let r = row("allow id 046d:*");
        assert_eq!((r.reach, r.device_id.as_str()), (Reach::Narrowed, "046d:*"));
        assert_eq!(r.vendor, "", "only an exact id is looked up");
        let r = row("block via-port one-of { \"1-1\" \"1-2\" }");
        assert_eq!((r.reach, r.port.as_str()), (Reach::Narrowed, "1-1, 1-2"));
        let r = row("allow with-interface 08:*:*");
        assert_eq!(
            (r.reach, r.kinds.clone()),
            (Reach::Narrowed, vec![Kind::Storage])
        );
    }

    #[test]
    fn an_id_with_an_upper_case_digit_matches_no_device_and_is_shown_as_written() {
        let r = row("allow id 046D:C31C serial \"A1\"");
        assert_eq!((r.reach, r.reach.key()), (Reach::NoDevice, "noDevice"));
        assert_eq!(r.device_id, "046D:C31C");
        assert_eq!(r.vendor, "Logitech, Inc.", "the maker is still named");
        let r = row("block id 046D:*");
        assert_eq!((r.reach, r.device_id.as_str()), (Reach::NoDevice, "046D:*"));
        assert_eq!(row("allow id 046d:c31c").reach, Reach::AnyOfModel);
    }

    // match-all compares a device's id with the rule's value, so a wildcard value fits no device
    #[test]
    fn a_match_all_id_with_a_wildcard_matches_no_device() {
        assert_eq!(row("allow id match-all { 046d:* }").reach, Reach::NoDevice);
        assert_eq!(
            row("allow id match-all { 046d:c31c }").reach,
            Reach::AnyOfModel
        );
    }

    #[test]
    fn the_comment_and_every_target_are_kept() {
        assert_eq!(
            row("allow id 046d:c31c # my keyboard").comment,
            "my keyboard"
        );
        for (text, key) in [
            ("allow", "allow"),
            ("block", "block"),
            ("reject", "reject"),
            ("match", "match"),
            ("device", "device"),
        ] {
            assert_eq!(row(text).target_key(), key);
        }
    }

    #[test]
    fn an_id_the_database_does_not_know_is_still_shown() {
        let r = row("allow id dead:beef");
        assert_eq!((r.vendor.as_str(), r.product.as_str()), ("", ""));
        assert_eq!(r.label(), "dead:beef");
        assert_eq!(row("allow").label(), "");
    }

    #[test]
    fn the_rule_text_and_device_strings_are_plain_text() {
        let r = row("allow id 046d:c31c name \"a\\xe2\\x80\\xaeb\\x1b[31m<b>x</b>\"");
        assert_eq!(r.name, "ab[31m<b>x</b>");
        assert!(!r.text.contains('\u{202e}'));
        assert!(
            r.raw.contains("\\xe2\\x80\\xae"),
            "the raw text is the daemon's, untouched"
        );
        let long = format!("allow name \"{}\"", "n".repeat(3000));
        assert_eq!(row(&long).text.chars().count(), TEXT_LIMIT);
        assert_eq!(row(&long).name.chars().count(), 64);
    }

    #[test]
    fn a_rule_that_cannot_be_read_is_shown_as_written_with_the_reason() {
        let r = row("allow frobnicate \"\\u{202e}x\" 3");
        assert_eq!(
            (r.target, r.target_key(), r.reach),
            (None, "unreadable", Reach::Unknown)
        );
        assert!(!r.readable());
        assert_ne!(r.problem, "");
        assert!(r.text.starts_with("allow frobnicate"));
        assert_eq!(r.label(), "");
    }

    #[test]
    fn rows_keep_the_policys_order() {
        let listed = [line(5, "block"), line(2, "allow id 046d:c31c")];
        let ids: Vec<u32> = rows(&listed, &UsbIds::default())
            .iter()
            .map(|r| r.id.0)
            .collect();
        assert_eq!(ids, [5, 2]);
    }

    #[test]
    fn failed_calls_have_stable_keys() {
        assert_eq!(error_key(&Error::NotAuthorized), "denied");
        assert_eq!(error_key(&Error::NotRunning), "notRunning");
        assert_eq!(error_key(&Error::Other("x".into())), "error");
    }
}

mod changes {
    use super::*;

    fn r(id: u32, text: &str) -> Row {
        Row::new(&line(id, text), &UsbIds::default())
    }

    #[test]
    fn nothing_changed_is_no_change() {
        let a = [r(1, "block"), r(2, "allow")];
        assert_eq!(diff(&a, &a), Some(vec![]));
    }

    #[test]
    fn a_rule_added_in_the_middle_removed_or_edited_is_one_step_each() {
        let old = [r(1, "block"), r(3, "allow")];
        let new = [r(1, "block"), r(2, "reject"), r(3, "allow")];
        assert_eq!(diff(&old, &new), Some(vec![Change::Insert(1)]));
        assert_eq!(diff(&new, &old), Some(vec![Change::Remove(1)]));
        let edited = [r(1, "block"), r(3, "block")];
        assert_eq!(diff(&old, &edited), Some(vec![Change::Update(1)]));
    }

    #[test]
    fn removals_come_from_the_end_so_each_index_holds() {
        let old = [r(1, "block"), r(2, "allow"), r(3, "reject")];
        let new = [r(2, "allow")];
        assert_eq!(
            diff(&old, &new),
            Some(vec![Change::Remove(2), Change::Remove(0)])
        );
    }

    #[test]
    fn rules_that_changed_places_need_the_whole_list_replaced() {
        let old = [r(1, "block"), r(2, "allow")];
        let new = [r(2, "allow"), r(1, "block")];
        assert_eq!(diff(&old, &new), None);
    }
}

mod removing {
    use super::*;

    fn keyboard_daemon() -> (FakeDaemon, crate::daemon::DeviceHandle) {
        let daemon = FakeDaemon::new()
            .with_rule_file(vec![rule("block id dead:beef"), rule("allow id 046d:c31c")]);
        let handle = daemon.plug(PluggedDevice::new(0x046d, 0xc31c, "Keyboard"));
        (daemon, handle)
    }

    #[test]
    fn a_rule_is_removed_and_the_file_follows() {
        let (daemon, _) = keyboard_daemon();
        assert_eq!(remove(&daemon, 0, false), RemoveOutcome::Done);
        assert_eq!(daemon.rule_file(), [rule("allow id 046d:c31c")]);
        assert_eq!(lines(&daemon).len(), 1);
    }

    #[test]
    fn removing_the_rule_that_allows_the_only_keyboard_asks_first() {
        let (daemon, _) = keyboard_daemon();
        let RemoveOutcome::NeedsConfirmation { lockout, names } = remove(&daemon, 1, false) else {
            panic!("the guard must ask");
        };
        assert_eq!(lockout.certainty, Certainty::Certain);
        assert_eq!(names, ["Keyboard"]);
        assert_eq!(lines(&daemon).len(), 2, "nothing was removed");
        let again = remove(&daemon, 1, false);
        assert_eq!(again.key(), "confirmCertain");
        assert_eq!(remove(&daemon, 1, true), RemoveOutcome::Done);
        assert_eq!(daemon.rule_file(), [rule("block id dead:beef")]);
    }

    #[test]
    fn another_input_device_that_stays_allowed_means_no_question() {
        let daemon = FakeDaemon::new()
            .with_rule_file(vec![rule("allow id 046d:c31c"), rule("allow id 1234:0001")]);
        let _ = daemon.plug(PluggedDevice::new(0x046d, 0xc31c, "Keyboard"));
        let _ = daemon.plug(PluggedDevice::new(0x1234, 0x0001, "Other keyboard"));
        assert_eq!(remove(&daemon, 0, false), RemoveOutcome::Done);
    }

    #[test]
    fn a_rule_that_lets_the_default_decide_is_judged_by_the_default() {
        let (daemon, _) = keyboard_daemon();
        block_on(
            daemon.set_parameter(crate::daemon::Parameter::ImplicitPolicyTarget(
                crate::daemon::DeviceTarget::Allow,
            )),
        )
        .unwrap();
        assert_eq!(remove(&daemon, 1, false), RemoveOutcome::Done);
    }

    #[test]
    fn a_rule_that_changed_since_the_list_was_made_is_not_removed() {
        let (daemon, _) = keyboard_daemon();
        let listed = lines(&daemon);
        let stale = Removal {
            ticket: 1,
            id: listed[0].id,
            text: "block id dead:beef serial \"someone changed it\"".to_owned(),
            confirmed: true,
        };
        assert_eq!(
            block_on(perform_removal(&daemon, &devices(&daemon), &stale, 0)),
            RemoveOutcome::Changed
        );
        let gone = Removal {
            id: RuleId(99),
            text: listed[0].text.clone(),
            ..stale
        };
        let outcome = block_on(perform_removal(&daemon, &devices(&daemon), &gone, 0));
        assert_eq!((outcome.key(), outcome.detail().as_str()), ("changed", ""));
        assert_eq!(lines(&daemon).len(), 2);
    }

    #[test]
    fn a_denied_removal_changes_nothing_and_says_so() {
        let (daemon, _) = keyboard_daemon();
        daemon.fail_next(Call::RemoveRule, Failure::PolkitDenied);
        let outcome = remove(&daemon, 0, false);
        assert_eq!(outcome, RemoveOutcome::Failed(Error::NotAuthorized));
        assert_eq!(outcome.key(), "denied");
        assert_eq!(outcome.detail(), "the system did not allow it");
        assert_eq!(lines(&daemon).len(), 2);
    }

    #[test]
    fn a_daemon_that_vanishes_is_reported_as_not_running() {
        let (daemon, _) = keyboard_daemon();
        let listed = lines(&daemon);
        let removal = Removal {
            ticket: 1,
            id: listed[0].id,
            text: listed[0].text.clone(),
            confirmed: false,
        };
        let known = devices(&daemon);
        daemon.fail_next(Call::ListRules, Failure::DaemonVanished);
        let outcome = block_on(perform_removal(&daemon, &known, &removal, 0));
        assert_eq!(outcome.key(), "notRunning");
    }

    #[test]
    fn a_rule_the_parser_cannot_read_is_deleted_like_any_other() {
        let daemon = FakeDaemon::new()
            .with_rule_file(vec![rule("block id dead:beef")])
            .with_unparsed_rule("allow frobnicate 3");
        let listed = lines(&daemon);
        assert_eq!(listed.len(), 2);
        assert!(listed[1].rule.is_err());
        assert_eq!(listed[1].text, "allow frobnicate 3");
        assert_eq!(remove(&daemon, 1, false), RemoveOutcome::Done);
        assert_eq!(lines(&daemon).len(), 1);
    }

    #[test]
    fn a_rule_that_cannot_be_read_is_not_counted_by_the_guard() {
        // The guard cannot evaluate a rule it cannot read, so it errs towards asking.
        let daemon = FakeDaemon::new()
            .with_rule_file(vec![rule("allow id 046d:c31c")])
            .with_unparsed_rule("allow frobnicate 3");
        let _ = daemon.plug(PluggedDevice::new(0x046d, 0xc31c, "Keyboard"));
        assert_eq!(remove(&daemon, 1, false), RemoveOutcome::Done);
        assert_eq!(remove(&daemon, 0, false).key(), "confirmCertain");
    }

    #[test]
    fn every_outcome_has_a_key() {
        assert_eq!(RemoveOutcome::Done.key(), "done");
        assert_eq!(RemoveOutcome::Busy.key(), "busy");
        assert_eq!(
            RemoveOutcome::Failed(Error::Other("x".into())).key(),
            "error"
        );
    }
}

#[test]
fn the_page_says_why_it_has_no_list() {
    // not connected wins over whatever was listed before
    assert_eq!(
        Status::of(false, true, false, 3),
        Some(Status::NotConnected)
    );
    assert_eq!(
        Status::of(false, false, true, 0),
        Some(Status::NotConnected)
    );
    assert_eq!(Status::of(true, false, false, 0), Some(Status::Loading));
    // a first listing that failed is told by its own message, not as loading
    assert_eq!(Status::of(true, false, true, 0), None);
    assert_eq!(Status::of(true, true, false, 0), Some(Status::Empty));
    assert_eq!(Status::of(true, true, true, 0), Some(Status::Empty));
    assert_eq!(Status::of(true, true, false, 2), None);
    // a later listing that failed leaves the rows it has on the page
    assert_eq!(Status::of(true, true, true, 2), None);
}
