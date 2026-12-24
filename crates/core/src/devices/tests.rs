use futures_executor::block_on;

use super::*;
use crate::daemon::{
    Call, Daemon, Device, DeviceHandle, DeviceTarget, Error, Failure, FakeDaemon, PluggedDevice,
};
use crate::guard::Certainty;
use crate::policy::Scope;
use crate::rule::{InterfaceType, Rule, Target};

fn listed(daemon: &FakeDaemon) -> Vec<Device> {
    block_on(daemon.list_devices(&Rule::new(Target::Match))).unwrap()
}

fn target_of(daemon: &FakeDaemon, handle: DeviceHandle) -> DeviceTarget {
    listed(daemon)
        .iter()
        .find(|d| d.handle == handle)
        .unwrap()
        .target
}

fn act(daemon: &FakeDaemon, handle: DeviceHandle, action: Action, confirmed: bool) -> Outcome {
    let request = Request {
        ticket: 1,
        device: handle,
        action,
        confirmed,
    };
    block_on(perform(daemon, &listed(daemon), &request, 0))
}

fn stick(name: &str) -> PluggedDevice {
    let mut stick = PluggedDevice::new(0x0781, 0x5567, name);
    stick.interfaces = vec![InterfaceType::Protocol(8, 6, 0x50)];
    stick
}

mod text {
    use super::super::text::{LIMIT, sanitize};

    #[test]
    fn markup_stays_text_but_control_and_bidi_characters_go() {
        assert_eq!(sanitize("<b>USB</b>\u{1b}[31m", LIMIT), "<b>USB</b>[31m");
        assert_eq!(
            sanitize("a\u{202e}b\u{200b}c\u{2066}d\u{feff}", LIMIT),
            "abcd"
        );
        assert_eq!(sanitize("a\0b\u{7f}c\u{85}d", LIMIT), "abc d");
        // default-ignorable: a variation selector, Hangul fillers, a combining grapheme joiner
        assert_eq!(
            sanitize(
                "a\u{fe0f}b\u{3164}c\u{115f}d\u{ffa0}e\u{34f}f\u{e0100}g",
                LIMIT
            ),
            "abcdefg"
        );
    }

    #[test]
    fn whitespace_folds_and_the_ends_are_trimmed() {
        assert_eq!(
            sanitize("  Log\n\ttech \r\n Mouse  ", LIMIT),
            "Log tech Mouse"
        );
        assert_eq!(sanitize("\n\u{200e}", LIMIT), "");
    }

    #[test]
    fn long_text_is_cut_with_an_ellipsis_on_a_character_boundary() {
        let long = "é".repeat(100);
        let cut = sanitize(&long, 10);
        assert_eq!(cut.chars().count(), 10);
        assert!(cut.ends_with('…'));
        assert_eq!(sanitize("exactly ten", 11), "exactly ten");
    }
}

#[test]
fn the_usb_id_database_gives_vendor_and_product_names() {
    let ids = UsbIds::parse(
        "# comment\n\n046d  Logitech, Inc.\n\tc31c  Keyboard K120\n\t\t00  an interface\n0781  SanDisk Corp.\n\t5567  Cruzer Blade\n\nC 00  (Defined at Interface level)\n\t01  Audio\n",
    );
    assert_eq!(ids.vendor(0x046d), Some("Logitech, Inc."));
    assert_eq!(ids.product(0x046d, 0xc31c), Some("Keyboard K120"));
    assert_eq!(ids.product(0x0781, 0x5567), Some("Cruzer Blade"));
    assert_eq!(ids.product(0x0781, 0xc31c), None);
    assert_eq!(ids.vendor(0x0001), None);
}

#[test]
fn without_a_database_the_ids_are_empty() {
    let none = UsbIds::load_from([std::path::Path::new("/nonexistent/usb.ids")]);
    assert_eq!(none, UsbIds::default());
    assert_eq!(none.vendor(0x046d), None);
}

#[test]
fn a_device_is_shown_as_its_first_kind_with_the_others_after() {
    let kinds = |i: &[InterfaceType]| Kind::of_interfaces(i);
    assert_eq!(kinds(&[InterfaceType::Protocol(3, 1, 1)]), [Kind::Keyboard]);
    assert_eq!(kinds(&[InterfaceType::Protocol(3, 1, 2)]), [Kind::Mouse]);
    assert_eq!(kinds(&[InterfaceType::Protocol(3, 0, 0)]), [Kind::Input]);
    assert_eq!(
        kinds(&[
            InterfaceType::Class(8),
            InterfaceType::Protocol(3, 1, 1),
            InterfaceType::Class(8)
        ]),
        [Kind::Keyboard, Kind::Storage]
    );
    assert_eq!(
        kinds(&[InterfaceType::Protocol(0xe0, 1, 1)]),
        [Kind::Bluetooth]
    );
    assert_eq!(kinds(&[InterfaceType::Class(9)]), [Kind::Hub]);
    assert_eq!(kinds(&[InterfaceType::Class(0xff)]), [Kind::Other]);
    assert_eq!(kinds(&[]), [Kind::Other]);
}

#[test]
fn a_row_holds_safe_text_names_from_the_database_and_the_kind() {
    let daemon = FakeDaemon::new();
    let mut plugged = PluggedDevice::new(0x046d, 0xc31c, "USB \u{202e}Keyboard\n<i>x</i>");
    plugged.port = "1-4".to_owned();
    let handle = daemon.plug(plugged);
    let ids = UsbIds::parse("046d  Logitech\n\tc31c  Keyboard K120\n");
    let rows = rows(&listed(&daemon), &ids);
    let row = &rows[0];
    assert_eq!(row.handle, handle);
    assert_eq!(row.name, "USB Keyboard <i>x</i>");
    assert_eq!(
        (row.vendor.as_str(), row.product.as_str()),
        ("Logitech", "Keyboard K120")
    );
    assert_eq!(row.id, "046d:c31c");
    assert_eq!(row.kinds, [Kind::Keyboard]);
    assert!(row.input);
    assert_eq!(row.port, "1-4");
    assert_eq!(row.state, DeviceTarget::Block);
    assert_eq!(row.scope, Scope::AnyOfModel);
}

#[test]
fn a_device_with_a_serial_is_one_unit_and_without_it_any_of_its_model() {
    let daemon = FakeDaemon::new();
    let mut serial = stick("Serial stick");
    serial.serial = "S1".to_owned();
    let _ = daemon.plug(serial);
    let _ = daemon.plug(stick("Plain stick"));
    let rows = rows(&listed(&daemon), &UsbIds::default());
    assert_eq!(rows[0].scope, Scope::ThisUnit);
    assert_eq!(rows[1].scope, Scope::AnyOfModel);
    assert!(!rows[0].input);
    assert_eq!(rows[1].label(), "Plain stick");
}

// #206: how each device reaches the computer
#[test]
fn a_row_says_whether_a_device_is_built_in_in_a_port_of_the_computer_or_behind_a_hub() {
    let daemon = FakeDaemon::new();
    let mut root = PluggedDevice::new(0x1d6b, 0x0002, "xHCI Host Controller");
    root.interfaces = vec![InterfaceType::Class(9)];
    root.hash = "hash-root-hub".to_owned();
    root.parent_hash = "hash-controller".to_owned();
    root.port = "usb1".to_owned();
    root.connect_type = String::new();
    let root = daemon.plug(root);

    let mut hub = PluggedDevice::new(0x05e3, 0x0610, "");
    hub.interfaces = vec![InterfaceType::Class(9)];
    hub.port = "1-2".to_owned();
    let hub_hash = hub.hash.clone();
    let hub = daemon.plug(hub);

    let mut behind = stick("Behind");
    behind.parent_hash = hub_hash;
    behind.port = "1-2.1".to_owned();
    behind.connect_type = String::new();
    let behind = daemon.plug(behind);

    let mut camera = PluggedDevice::new(0x04f2, 0xb604, "Integrated Camera");
    camera.port = "1-5".to_owned();
    camera.connect_type = "hardwired".to_owned();
    camera.hash = "hash-camera".to_owned();
    let camera = daemon.plug(camera);

    let mut lost = stick("Lost");
    lost.parent_hash = "a-hub-not-listed".to_owned();
    lost.port = "3-1.4".to_owned();
    lost.hash = "hash-lost".to_owned();
    let lost = daemon.plug(lost);

    let odd = daemon.plug_described("id 1234:5679 frobnicate 3");

    let ids = UsbIds::parse("05e3  Genesys Logic, Inc.\n\t0610  Hub\n");
    let rows = rows(&listed(&daemon), &ids);
    let link = |handle| {
        rows.iter()
            .find(|r| r.handle == handle)
            .unwrap()
            .link
            .clone()
    };
    assert_eq!(link(root), Link::BuiltIn);
    assert_eq!(link(hub), Link::Computer);
    // a hub with no name of its own is named from the database
    assert_eq!(
        link(behind),
        Link::Hub("Genesys Logic, Inc. Hub".to_owned())
    );
    assert_eq!(link(camera), Link::BuiltIn);
    assert_eq!(link(lost), Link::Hub(String::new()));
    assert_eq!(link(odd), Link::Unknown);
    assert_eq!(
        (link(behind).hub(), link(hub).hub()),
        ("Genesys Logic, Inc. Hub", "")
    );
}

// #206: a hub wired inside the computer is part of it, so its ports are the computer's
#[test]
fn a_device_behind_a_built_in_hub_is_in_a_port_of_the_computer() {
    let daemon = FakeDaemon::new();
    let mut internal = PluggedDevice::new(0x8087, 0x0a2b, "Internal Hub");
    internal.interfaces = vec![InterfaceType::Class(9)];
    internal.port = "1-1".to_owned();
    internal.connect_type = "hardwired".to_owned();
    let parent = internal.hash.clone();
    let _ = daemon.plug(internal);
    let mut socket = stick("Socket");
    socket.port = "1-1.2".to_owned();
    socket.parent_hash = parent;
    let socket = daemon.plug(socket);
    let rows = rows(&listed(&daemon), &UsbIds::default());
    let row = rows.iter().find(|r| r.handle == socket).unwrap();
    assert_eq!(row.link, Link::Computer);
}

#[test]
fn events_keep_the_list_current() {
    use futures_util::{FutureExt, StreamExt};
    let daemon = FakeDaemon::new();
    let first = daemon.plug(stick("one"));
    let mut devices = listed(&daemon);
    let mut events = block_on(daemon.events()).unwrap();
    let mut settle = |devices: &mut Vec<Device>| {
        let mut changed = false;
        while let Some(Some(event)) = events.next().now_or_never() {
            changed |= apply_event(devices, &event);
        }
        changed
    };

    let second = daemon.plug(stick("two"));
    assert!(settle(&mut devices));
    assert_eq!(devices.len(), 2);

    block_on(daemon.apply_device_policy(first, DeviceTarget::Allow, false)).unwrap();
    assert!(settle(&mut devices));
    let state =
        |devices: &[Device], handle| devices.iter().find(|d| d.handle == handle).unwrap().target;
    assert_eq!(state(&devices, first), DeviceTarget::Allow);
    assert_eq!(state(&devices, second), DeviceTarget::Block);

    daemon.unplug(second);
    assert!(settle(&mut devices));
    assert_eq!(devices.len(), 1);
    assert!(!settle(&mut devices));
}

#[test]
fn the_diff_inserts_removes_and_updates_in_place() {
    let daemon = FakeDaemon::new();
    let a = daemon.plug(stick("a"));
    let b = daemon.plug(stick("b"));
    let ids = UsbIds::default();
    let old = rows(&listed(&daemon), &ids);

    block_on(daemon.apply_device_policy(b, DeviceTarget::Allow, false)).unwrap();
    let c = daemon.plug(stick("c"));
    daemon.unplug(a);
    let new = rows(&listed(&daemon), &ids);
    assert_eq!(
        new.iter().map(|r| r.handle).collect::<Vec<_>>(),
        [c, b],
        "blocked first"
    );
    assert_eq!(
        diff(&old, &new),
        [
            Change::Remove(1),
            Change::Remove(0),
            Change::Insert(0),
            Change::Insert(1)
        ],
        "an allowed device moves to the other group"
    );
    assert_eq!(diff(&new, &new), []);
    let mut renamed = new.clone();
    renamed[1].name = "other".into();
    assert_eq!(diff(&new, &renamed), [Change::Update(1)]);
    assert_eq!(
        [Group::Blocked, Group::Allowed].map(|group| group.count(&new)),
        [1, 1]
    );
}

#[test]
fn a_row_offers_allow_unless_allowed_and_nothing_while_a_request_waits() {
    let offer = |state, busy| Offer::of(Some(state), true, false, busy);
    let blocked = offer(DeviceTarget::Block, false);
    assert!(blocked.allow && blocked.block && blocked.always_offered && blocked.allow_always);
    let allowed = offer(DeviceTarget::Allow, false);
    assert!(!allowed.allow, "it is allowed already");
    assert!(allowed.block && allowed.allow_always);
    assert!(offer(DeviceTarget::Reject, false).allow);
    let waiting = offer(DeviceTarget::Block, true);
    assert!(!waiting.allow && !waiting.block && !waiting.allow_always);
    assert!(waiting.always_offered, "the button stays on the row");
    assert!(
        Offer::of(None, true, false, false).allow,
        "a device the daemon says nothing of can be allowed"
    );
}

#[test]
fn a_device_that_cannot_be_read_is_not_offered_allow_always_or_its_badge() {
    let unreadable = Offer::of(Some(DeviceTarget::Block), false, true, false);
    assert!(unreadable.allow && unreadable.block);
    assert!(!unreadable.always_offered && !unreadable.allow_always);
    assert!(!unreadable.any_of_model, "no rule, so nothing to say of it");
    assert!(Offer::of(Some(DeviceTarget::Block), true, true, false).any_of_model);
    assert!(!Offer::of(Some(DeviceTarget::Block), true, false, false).any_of_model);
}

#[test]
fn allow_authorizes_now_and_writes_no_rule() {
    let daemon = FakeDaemon::new();
    let handle = daemon.plug(stick("stick"));
    assert_eq!(act(&daemon, handle, Action::Allow, false), Outcome::Done);
    assert_eq!(target_of(&daemon, handle), DeviceTarget::Allow);
    assert_eq!(block_on(daemon.list_rules(None)).unwrap().len(), 0);
}

// #128: a device this app cannot read is still there to allow or block, by its handle
#[test]
fn a_device_that_cannot_be_read_is_shown_and_acted_on_but_gets_no_rule_of_ours() {
    let daemon = FakeDaemon::new();
    let odd = daemon.plug_described("id 1234:5679 frobnicate 3");
    let row = &rows(&listed(&daemon), &UsbIds::default())[0];
    assert_eq!(row.name, "block id 1234:5679 frobnicate 3");
    assert!(!row.input);

    let always = act(
        &daemon,
        odd,
        Action::AllowAlways { only_port: false },
        false,
    );
    assert!(
        matches!(
            &always,
            Outcome::Failed { error: Error::Unreadable(u), policy_changed: false }
                if u.text.contains("frobnicate")
        ),
        "{always:?}"
    );
    assert_eq!(daemon.save_count(), 0, "no rule is written from a guess");
    assert_eq!(target_of(&daemon, odd), DeviceTarget::Block);

    assert_eq!(act(&daemon, odd, Action::Allow, false), Outcome::Done);
    assert_eq!(target_of(&daemon, odd), DeviceTarget::Allow);
}

#[test]
fn block_writes_a_block_rule_that_keeps_it_blocked_after_a_restart() {
    let daemon = FakeDaemon::new();
    let handle = daemon.plug(stick("stick"));
    act(&daemon, handle, Action::Allow, false);
    assert_eq!(act(&daemon, handle, Action::Block, false), Outcome::Done);
    daemon.restart();
    let handle = listed(&daemon)[0].handle;
    assert_eq!(target_of(&daemon, handle), DeviceTarget::Block);
    assert_eq!(daemon.rule_file().len(), 1);
}

#[test]
fn blocking_the_only_input_device_asks_first_and_changes_nothing() {
    let daemon = FakeDaemon::new();
    let keyboard = daemon.plug(PluggedDevice::new(0x046d, 0xc31c, "Keyboard"));
    act(&daemon, keyboard, Action::Allow, false);
    let Outcome::NeedsConfirmation { lockout, names } =
        act(&daemon, keyboard, Action::Block, false)
    else {
        panic!("no warning");
    };
    assert_eq!(lockout.certainty, Certainty::Certain);
    assert_eq!(names, ["Keyboard"]);
    assert_eq!(target_of(&daemon, keyboard), DeviceTarget::Allow);

    assert_eq!(act(&daemon, keyboard, Action::Block, true), Outcome::Done);
    assert_eq!(target_of(&daemon, keyboard), DeviceTarget::Block);
}

#[test]
fn blocking_one_of_two_keyboards_or_a_stick_does_not_ask() {
    let daemon = FakeDaemon::new();
    let one = daemon.plug(PluggedDevice::new(0x046d, 0xc31c, "One"));
    let two = daemon.plug(PluggedDevice::new(0x046d, 0xc31d, "Two"));
    let usb = daemon.plug(stick("stick"));
    for handle in [one, two, usb] {
        act(&daemon, handle, Action::Allow, false);
    }
    assert_eq!(act(&daemon, usb, Action::Block, false), Outcome::Done);
    assert_eq!(act(&daemon, one, Action::Block, false), Outcome::Done);
}

#[test]
fn allow_always_survives_a_restart_and_matches_behind_another_hub() {
    let daemon = FakeDaemon::new();
    let handle = daemon.plug(stick("stick"));
    assert_eq!(
        act(
            &daemon,
            handle,
            Action::AllowAlways { only_port: false },
            false
        ),
        Outcome::Done
    );
    assert_eq!(target_of(&daemon, handle), DeviceTarget::Allow);
    let rules = block_on(daemon.list_rules(None)).unwrap();
    assert_eq!(rules.len(), 1);
    assert_eq!(rules[0].rule.target(), Target::Allow);
    assert_eq!(daemon.rule_file().len(), 1);

    daemon.restart();
    let handle = listed(&daemon)[0].handle;
    assert_eq!(target_of(&daemon, handle), DeviceTarget::Allow);

    daemon.unplug(handle);
    let mut elsewhere = stick("stick");
    elsewhere.parent_hash = "another-hub".to_owned();
    elsewhere.port = "3-2.1".to_owned();
    let behind = daemon.plug(elsewhere);
    assert_eq!(target_of(&daemon, behind), DeviceTarget::Allow);
}

#[test]
fn allow_always_only_in_this_port_does_not_match_another_port() {
    let daemon = FakeDaemon::new();
    let handle = daemon.plug(stick("stick"));
    act(
        &daemon,
        handle,
        Action::AllowAlways { only_port: true },
        false,
    );
    daemon.unplug(handle);
    let mut elsewhere = stick("stick");
    elsewhere.port = "2-2".to_owned();
    assert_eq!(
        target_of(&daemon, daemon.plug(elsewhere)),
        DeviceTarget::Block
    );
    assert_eq!(
        target_of(&daemon, daemon.plug(stick("stick"))),
        DeviceTarget::Allow
    );
}

#[test]
fn allow_always_after_block_replaces_the_block_rule_so_it_survives_a_restart() {
    let daemon = FakeDaemon::new();
    let handle = daemon.plug(stick("mine"));
    act(&daemon, handle, Action::Allow, false);
    act(&daemon, handle, Action::Block, false);
    assert_eq!(daemon.rule_file()[0].target(), Target::Block);

    assert_eq!(
        act(
            &daemon,
            handle,
            Action::AllowAlways { only_port: false },
            false
        ),
        Outcome::Done
    );
    let file = daemon.rule_file();
    assert_eq!(file.len(), 1);
    assert_eq!(file[0].target(), Target::Allow);
    daemon.restart();
    assert_eq!(listed(&daemon)[0].target, DeviceTarget::Allow);
}

#[test]
fn allow_always_goes_before_a_later_block_rule_and_after_the_rules_before_it() {
    let daemon = FakeDaemon::new();
    let mut bystander = PluggedDevice::new(0x1111, 0x2222, "bystander");
    bystander.interfaces = vec![InterfaceType::Class(0xff)];
    let bystander = daemon.plug(bystander);
    act(
        &daemon,
        bystander,
        Action::AllowAlways { only_port: false },
        false,
    );
    let handle = daemon.plug(stick("mine"));
    act(&daemon, handle, Action::Block, false);
    assert_eq!(daemon.rule_file().len(), 2);

    assert_eq!(
        act(
            &daemon,
            handle,
            Action::AllowAlways { only_port: false },
            false
        ),
        Outcome::Done
    );
    daemon.restart();
    let after = listed(&daemon);
    assert!(
        after.iter().all(|d| d.target == DeviceTarget::Allow),
        "{after:?}"
    );
}

// The daemon takes the first rule that applies, whatever its target, and rejects a device it
// finds a `match` rule for: the allow rule has to come before it, as before a block rule.
#[test]
fn allow_always_goes_before_a_match_rule_that_applies() {
    let daemon = FakeDaemon::new().with_rule_file(vec![
        "allow id 1111:2222".parse().unwrap(),
        "match with-interface 08:*:*".parse().unwrap(),
    ]);
    let handle = daemon.plug(stick("mine"));
    assert_eq!(target_of(&daemon, handle), DeviceTarget::Reject);
    assert_eq!(
        act(
            &daemon,
            handle,
            Action::AllowAlways { only_port: false },
            false
        ),
        Outcome::Done
    );
    let file = daemon.rule_file();
    assert_eq!(file.len(), 3);
    assert_eq!(file[1].target(), Target::Allow);
    assert_eq!(file[2].target(), Target::Match);
    daemon.restart();
    assert_eq!(listed(&daemon)[0].target, DeviceTarget::Allow);
}

#[test]
fn allow_always_says_when_a_broader_match_rule_is_first_and_still_wins() {
    let daemon =
        FakeDaemon::new().with_rule_file(vec!["match with-interface 08:*:*".parse().unwrap()]);
    let handle = daemon.plug(stick("mine"));
    assert_eq!(
        act(
            &daemon,
            handle,
            Action::AllowAlways { only_port: false },
            false
        ),
        Outcome::Shadowed
    );
    assert_eq!(target_of(&daemon, handle), DeviceTarget::Allow);
}

#[test]
fn allow_always_says_when_a_broader_block_rule_still_wins() {
    let daemon =
        FakeDaemon::new().with_rule_file(vec!["block with-interface 08:*:*".parse().unwrap()]);
    let handle = daemon.plug(stick("mine"));
    assert_eq!(
        act(
            &daemon,
            handle,
            Action::AllowAlways { only_port: false },
            false
        ),
        Outcome::Shadowed
    );
    assert_eq!(target_of(&daemon, handle), DeviceTarget::Allow);
}

#[test]
fn a_polkit_denial_leaves_the_device_unchanged() {
    let daemon = FakeDaemon::new();
    let handle = daemon.plug(stick("stick"));
    daemon.fail_next(Call::ApplyDevicePolicy, Failure::PolkitDenied);
    assert_eq!(
        act(&daemon, handle, Action::Allow, false),
        Outcome::Failed {
            error: Error::NotAuthorized,
            policy_changed: false
        }
    );
    assert_eq!(target_of(&daemon, handle), DeviceTarget::Block);
}

#[test]
fn allow_always_says_when_its_rule_was_written_but_the_device_was_not_allowed() {
    let daemon = FakeDaemon::new();
    let handle = daemon.plug(stick("stick"));
    daemon.fail_next(Call::ApplyDevicePolicy, Failure::PolkitDenied);
    assert_eq!(
        act(
            &daemon,
            handle,
            Action::AllowAlways { only_port: false },
            false
        ),
        Outcome::Failed {
            error: Error::NotAuthorized,
            policy_changed: true
        }
    );
    assert_eq!(target_of(&daemon, handle), DeviceTarget::Block);

    // the rule is in the policy now, so asking again writes nothing and only allows the device
    assert_eq!(
        act(
            &daemon,
            handle,
            Action::AllowAlways { only_port: false },
            false
        ),
        Outcome::Done
    );
    assert_eq!(block_on(daemon.list_rules(None)).unwrap().len(), 1);
}

#[test]
fn a_denied_rule_write_stops_allow_always_before_anything_changes() {
    let daemon = FakeDaemon::new();
    let handle = daemon.plug(stick("stick"));
    daemon.fail_next(Call::AppendRule, Failure::PolkitDenied);
    assert_eq!(
        act(
            &daemon,
            handle,
            Action::AllowAlways { only_port: false },
            false
        ),
        Outcome::Failed {
            error: Error::NotAuthorized,
            policy_changed: false
        }
    );
    assert_eq!(block_on(daemon.list_rules(None)).unwrap().len(), 0);
    assert_eq!(target_of(&daemon, handle), DeviceTarget::Block);
}

#[test]
fn a_device_that_is_gone_is_reported() {
    let daemon = FakeDaemon::new();
    assert_eq!(
        act(&daemon, DeviceHandle(99), Action::Allow, false),
        Outcome::Gone
    );
}

#[test]
fn outcomes_have_stable_keys() {
    let denied = Outcome::Failed {
        error: Error::NotAuthorized,
        policy_changed: false,
    };
    assert_eq!(denied.key(), "denied");
    let keys = [
        Outcome::Done,
        Outcome::Gone,
        Outcome::Busy,
        Outcome::Shadowed,
        denied,
    ];
    let mut names: Vec<_> = keys.iter().map(Outcome::key).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), keys.len());
}

/// Only the outcome that asks first names devices.
#[test]
fn an_outcome_names_the_devices_only_when_it_asks() {
    let asks = Outcome::NeedsConfirmation {
        lockout: crate::guard::Lockout {
            certainty: Certainty::Certain,
            when: crate::guard::When::Now,
            devices: Vec::new(),
        },
        names: vec!["Keyboard".to_owned()],
    };
    assert_eq!(asks.names(), ["Keyboard"]);
    assert_eq!(Outcome::Gone.names(), [] as [String; 0]);
}

#[test]
fn a_row_says_the_first_of_its_kinds_and_other_when_it_has_none() {
    let daemon = FakeDaemon::new();
    let _handle = daemon.plug(PluggedDevice::new(0x046d, 0xc31c, "USB Keyboard"));
    let mut row = rows(&listed(&daemon), &UsbIds::parse("")).remove(0);
    row.kinds = vec![Kind::Mouse, Kind::Storage];
    assert_eq!(row.kind(), Kind::Mouse);
    row.kinds.clear();
    assert_eq!(row.kind(), Kind::Other);
}
