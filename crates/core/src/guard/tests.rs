use futures_executor::block_on;

use super::*;
use crate::daemon::{Daemon, FakeDaemon, PluggedDevice};
use crate::rule::{Rule, parse_rule};

fn rule(text: &str) -> Rule {
    parse_rule(text).unwrap_or_else(|e| panic!("{text}: {e}"))
}

fn rules(texts: &[&str]) -> Vec<Rule> {
    texts.iter().map(|t| rule(t)).collect()
}

/// A device as `listDevices` shows it.
fn device(handle: u32, target: DeviceTarget, text: &str) -> Device {
    Device {
        handle: DeviceHandle(handle),
        target,
        rule: rule(text),
        unreadable: None,
    }
}

fn keyboard(handle: u32) -> Device {
    device(
        handle,
        DeviceTarget::Allow,
        &format!(
            "allow id 046d:c31c name \"Keyboard\" hash \"kb{handle}\" parent-hash \"root\" via-port \"1-1\" with-interface 03:01:01 with-connect-type \"hotplug\""
        ),
    )
}

fn mouse(handle: u32) -> Device {
    device(
        handle,
        DeviceTarget::Allow,
        &format!(
            "allow id 046d:c077 name \"Mouse\" hash \"mouse{handle}\" parent-hash \"root\" with-interface 03:01:02"
        ),
    )
}

fn flash_drive(handle: u32) -> Device {
    device(
        handle,
        DeviceTarget::Allow,
        &format!(
            "allow id 0781:5581 serial \"0123\" hash \"flash{handle}\" parent-hash \"root\" with-interface 08:06:50"
        ),
    )
}

fn hub(handle: u32) -> Device {
    device(
        handle,
        DeviceTarget::Allow,
        &format!(
            "allow id 05e3:0610 name \"Hub\" hash \"hub{handle}\" parent-hash \"root\" with-interface 09:00:00"
        ),
    )
}

/// The root hub the other devices hang from: its parent is the controller, which is no device.
fn root_hub(handle: u32) -> Device {
    device(
        handle,
        DeviceTarget::Allow,
        "allow id 1d6b:0002 name \"xHCI Host Controller\" hash \"root\" parent-hash \"controller\" via-port \"usb1\" with-interface 09:00:00",
    )
}

fn behind_hub(mut device: Device, hub: u32) -> Device {
    let text = device
        .rule
        .to_string()
        .replace("parent-hash \"root\"", &format!("parent-hash \"hub{hub}\""));
    device.rule = rule(&text);
    device
}

fn fate_of(device: &Device, texts: &[&str], implicit: DeviceTarget) -> Fate {
    fate(device, &rules(texts), implicit)
}

#[test]
fn input_is_hid_class() {
    assert!(is_input(&keyboard(1)));
    assert!(is_input(&mouse(2)));
    assert!(!is_input(&flash_drive(3)));
    assert!(!is_input(&hub(4)));
    let composite = device(
        5,
        DeviceTarget::Allow,
        "allow id 0001:0002 with-interface { 08:06:50 03:00:00 }",
    );
    assert!(is_input(&composite));
}

#[test]
fn first_matching_rule_wins_then_the_implicit_target() {
    let kb = keyboard(1);
    let block = DeviceTarget::Block;
    assert_eq!(fate_of(&kb, &[], block), Fate::Lost);
    assert_eq!(fate_of(&kb, &[], DeviceTarget::Allow), Fate::Stays);
    assert_eq!(
        fate_of(&kb, &["allow with-interface 03:*:*"], block),
        Fate::Stays
    );
    assert_eq!(
        fate_of(
            &kb,
            &["block id 046d:c31c", "allow with-interface 03:*:*"],
            block
        ),
        Fate::Lost
    );
    assert_eq!(
        fate_of(
            &kb,
            &["allow with-interface 03:*:*", "reject id 046d:c31c"],
            block
        ),
        Fate::Stays
    );
    assert_eq!(
        fate_of(&kb, &["reject id 046d:c31c"], DeviceTarget::Allow),
        Fate::Lost
    );
    // A rule that does not apply is skipped.
    assert_eq!(
        fate_of(&kb, &["block id 1234:5678", "allow id 046d:*"], block),
        Fate::Stays
    );
}

// The daemon takes the first rule that applies, whatever its target, and then cannot apply
// `match` or `device`: the device is not authorized.
#[test]
fn a_match_or_device_rule_that_applies_first_leaves_the_device_unauthorized() {
    let kb = keyboard(1);
    let allow = DeviceTarget::Allow;
    assert_eq!(
        fate_of(&kb, &["match id 046d:*", "allow id 046d:c31c"], allow),
        Fate::Lost
    );
    assert_eq!(
        fate_of(&kb, &["device id 046d:c31c", "allow id 046d:c31c"], allow),
        Fate::Lost
    );
    // One that does not apply is passed over like any other rule.
    assert_eq!(
        fate_of(
            &kb,
            &["match id 1234:*", "allow id 046d:c31c"],
            DeviceTarget::Block
        ),
        Fate::Stays
    );
    // An allow rule before it decides.
    assert_eq!(
        fate_of(
            &kb,
            &["allow id 046d:c31c", "match id 046d:*"],
            DeviceTarget::Block
        ),
        Fate::Stays
    );
    // One that may apply leaves the outcome open.
    assert_eq!(
        fate_of(
            &kb,
            &["match id 046d:* if random", "allow id 046d:c31c"],
            DeviceTarget::Block
        ),
        Fate::Unsure
    );
}

#[test]
fn a_match_rule_before_the_allow_rule_is_a_lockout() {
    let devices = [keyboard(1)];
    let shadowed = rules(&["match id 046d:*", "allow id 046d:c31c"]);
    let lockout = after_rules(&devices, &shadowed, DeviceTarget::Block, 0).expect("locked out");
    assert_eq!(lockout.certainty, Certainty::Certain);
    assert_eq!(
        lockout.devices,
        [AtRisk {
            device: DeviceHandle(1),
            fate: Fate::Lost
        }]
    );
}

#[test]
fn attributes_follow_the_daemon() {
    let kb = keyboard(1);
    let stays = |text: &str| fate_of(&kb, &[text], DeviceTarget::Block) == Fate::Stays;
    assert!(stays("allow id *:*"));
    assert!(stays("allow id 046d:*"));
    assert!(!stays("allow id 046e:*"));
    assert!(stays("allow id one-of { 1111:2222 046d:c31c }"));
    assert!(stays("allow id none-of { 1111:2222 }"));
    assert!(!stays("allow id none-of { 046d:* }"));
    assert!(stays("allow name \"Keyboard\""));
    assert!(!stays("allow name \"Other\""));
    assert!(stays("allow name one-of { \"a\" \"Keyboard\" }"));
    assert!(stays(
        "allow hash \"kb1\" parent-hash \"root\" via-port \"1-1\""
    ));
    assert!(!stays("allow parent-hash \"elsewhere\""));
    assert!(stays("allow with-connect-type \"hotplug\""));
    assert!(!stays("allow with-connect-type \"hardwired\""));
    // A serial the device does not have is the empty string.
    assert!(!stays("allow serial \"abc\""));
    assert!(stays("allow serial \"\""));
    assert!(stays("allow serial none-of { \"abc\" }"));
    // label is not compared.
    assert!(stays("allow label \"x\""));
}

// The daemon compares the digits of an id as text, and a device's are in lower case (#127).
#[test]
fn an_id_with_an_upper_case_digit_fits_no_device() {
    let kb = Subject::from_rule(&keyboard(1).rule);
    assert_eq!(applies(&rule("allow id 046d:c31c"), &kb), Verdict::Yes);
    assert_eq!(applies(&rule("allow id 046D:C31C"), &kb), Verdict::No);
    assert_eq!(applies(&rule("allow id 046d:C31C"), &kb), Verdict::No);
    assert_eq!(applies(&rule("allow id 046D:*"), &kb), Verdict::No);
    assert_eq!(
        fate_of(&keyboard(1), &["allow id 046D:C31C"], DeviceTarget::Block),
        Fate::Lost
    );
    let dead = |text: &str| id_fits_no_device(&rule(text));
    assert!(dead("allow id 046D:C31C"));
    assert!(dead("allow id 046D:*"));
    assert!(dead("allow id all-of { 046d:c31c 046D:C31C }"));
    assert!(dead("allow id one-of { 046D:C31C 046D:C077 }"));
    assert!(!dead("allow id one-of { 046D:C31C 046d:c31c }"));
    assert!(!dead("block id none-of { 046D:C31C }"));
    assert!(!dead("allow id 046d:c31c"));
    assert!(!dead("allow id *:*"));
    // match-all compares the reverse subset: a wildcard value fits no device's exact id
    assert!(dead("allow id match-all { 046d:* }"));
    assert!(dead("allow id match-all { 046d:* *:* }"));
    assert!(!dead("allow id match-all { 046d:* 046d:c31c }"));
    assert!(!dead("allow id match-all { 046d:c31c }"));
    assert!(!dead("allow name \"ABC\""));
    // one-of still fits through its lower-case value, none-of through the value it cannot fit
    assert_eq!(
        applies(&rule("allow id one-of { 046D:C31C 046d:c31c }"), &kb),
        Verdict::Yes
    );
    assert_eq!(
        applies(&rule("allow id none-of { 046D:C31C }"), &kb),
        Verdict::Yes
    );
}

#[test]
fn interface_sets() {
    let composite = device(
        1,
        DeviceTarget::Allow,
        "allow id 0001:0002 with-interface { 03:01:01 03:00:00 }",
    );
    let stays = |text: &str| fate_of(&composite, &[text], DeviceTarget::Block) == Fate::Stays;
    assert!(
        !stays("allow with-interface 03:*:*"),
        "equals needs the same size"
    );
    assert!(stays("allow with-interface all-of { 03:01:01 03:00:00 }"));
    assert!(stays("allow with-interface all-of { 03:*:* }"));
    assert!(!stays("allow with-interface all-of { 03:01:01 08:*:* }"));
    assert!(stays("allow with-interface one-of { 08:*:* 03:00:* }"));
    assert!(!stays("allow with-interface none-of { 03:01:* }"));
    assert!(stays("allow with-interface equals { 03:*:* 03:00:00 }"));
    assert!(stays(
        "allow with-interface equals-ordered { 03:01:01 03:00:00 }"
    ));
    assert!(!stays(
        "allow with-interface equals-ordered { 03:00:00 03:01:01 }"
    ));
    assert!(stays("allow with-interface match-all { 03:*:* }"));
    assert!(!stays("allow with-interface match-all { 03:01:* }"));
}

// Bytes that are not UTF-8 all read as U+FFFD: the daemon compares the bytes, and so does this.
#[test]
fn texts_that_are_not_utf8_are_compared_by_their_bytes() {
    let named = |name: &str| {
        device(
            1,
            DeviceTarget::Allow,
            &format!("allow id 1234:5678 name {name}"),
        )
    };
    let block = [r#"block name "a\xffb""#];
    assert_eq!(
        fate_of(&named(r#""a\xffb""#), &block, DeviceTarget::Allow),
        Fate::Lost
    );
    assert_eq!(
        fate_of(&named(r#""a\xfeb""#), &block, DeviceTarget::Allow),
        Fate::Stays,
        "another byte is another name, though both read the same"
    );
    // the replacement character itself is a third name
    assert_eq!(
        fate_of(&named(r#""a\xef\xbf\xbdb""#), &block, DeviceTarget::Allow),
        Fate::Stays
    );
    let listed = [r#"block name one-of { "x" "a\xfeb" }"#];
    assert_eq!(
        fate_of(&named(r#""a\xfeb""#), &listed, DeviceTarget::Allow),
        Fate::Lost
    );
}

#[test]
fn match_all_on_text_is_always_true_as_upstream_has_no_superset() {
    let kb = keyboard(1);
    assert_eq!(
        fate_of(
            &kb,
            &["allow name match-all { \"nothing\" }"],
            DeviceTarget::Block
        ),
        Fate::Stays
    );
}

#[test]
fn conditions_known_offline() {
    let kb = keyboard(1);
    let block = DeviceTarget::Block;
    assert_eq!(fate_of(&kb, &["allow if true"], block), Fate::Stays);
    assert_eq!(fate_of(&kb, &["allow if false"], block), Fate::Lost);
    assert_eq!(fate_of(&kb, &["allow if !false"], block), Fate::Stays);
    assert_eq!(fate_of(&kb, &["allow if !true"], block), Fate::Lost);
    assert_eq!(
        fate_of(&kb, &["allow if one-of { false true }"], block),
        Fate::Stays
    );
    assert_eq!(
        fate_of(&kb, &["allow if all-of { false true }"], block),
        Fate::Lost
    );
    assert_eq!(
        fate_of(&kb, &["allow if none-of { false }"], block),
        Fate::Stays
    );
    // The condition is not looked at when an attribute does not fit.
    assert_eq!(
        fate_of(
            &kb,
            &["allow id 0001:0001 if random", "block id 046d:c31c"],
            DeviceTarget::Allow
        ),
        Fate::Lost
    );
}

#[test]
fn conditions_unknown_offline_are_unsure() {
    let kb = keyboard(1);
    let block = DeviceTarget::Block;
    // May allow, else the implicit block.
    assert_eq!(fate_of(&kb, &["allow if random"], block), Fate::Unsure);
    assert_eq!(
        fate_of(&kb, &["allow if localtime(8:00-17:00)"], block),
        Fate::Unsure
    );
    // May block, else the implicit allow.
    assert_eq!(
        fate_of(&kb, &["block if !random"], DeviceTarget::Allow),
        Fate::Unsure
    );
    // The same outcome either way is certain.
    assert_eq!(
        fate_of(&kb, &["allow if random"], DeviceTarget::Allow),
        Fate::Stays
    );
    assert_eq!(fate_of(&kb, &["block if random"], block), Fate::Lost);
    // A known-false condition makes an unknown one irrelevant for all-of, a known-true one for one-of.
    assert_eq!(
        fate_of(&kb, &["allow if all-of { false random }"], block),
        Fate::Lost
    );
    assert_eq!(
        fate_of(&kb, &["allow if one-of { true random }"], block),
        Fate::Stays
    );
    assert_eq!(
        fate_of(&kb, &["allow if none-of { true random }"], block),
        Fate::Lost
    );
    // A certain rule after an unsure one still decides.
    assert_eq!(
        fate_of(&kb, &["block if random", "allow id 046d:c31c"], block),
        Fate::Unsure
    );
    assert_eq!(
        fate_of(&kb, &["allow if random", "allow id 046d:c31c"], block),
        Fate::Stays
    );
}

#[test]
fn the_last_keyboard_is_guarded() {
    let devices = [keyboard(1), flash_drive(2)];
    let lockout = after_rules(&devices, &[], DeviceTarget::Block, 0).expect("locked out");
    assert_eq!(lockout.certainty, Certainty::Certain);
    assert_eq!(lockout.when, When::Reenumeration);
    assert_eq!(
        lockout.devices,
        [AtRisk {
            device: DeviceHandle(1),
            fate: Fate::Lost
        }]
    );
}

#[test]
fn another_input_device_means_no_warning() {
    let devices = [keyboard(1), mouse(2)];
    // The mouse stays.
    let only_mouse = rules(&["allow with-interface 03:01:02"]);
    assert_eq!(
        after_rules(&devices, &only_mouse, DeviceTarget::Block, 0),
        None
    );
    // Both go.
    let lockout = after_rules(&devices, &[], DeviceTarget::Block, 0).expect("locked out");
    assert_eq!(lockout.devices.len(), 2);
    // A built-in keyboard or a Bluetooth mouse is left.
    assert_eq!(after_rules(&devices, &[], DeviceTarget::Block, 1), None);
}

#[test]
fn nothing_is_lost_when_nothing_was_working() {
    let mut blocked = keyboard(1);
    blocked.target = DeviceTarget::Block;
    // Blocked now, still blocked: no change, nothing to warn about.
    assert_eq!(
        after_rules(&[blocked.clone()], &[], DeviceTarget::Block, 0),
        None
    );
    // Blocked now, allowed later: it will work, so the allowed one is not the last.
    let devices = [blocked, mouse(2)];
    let allow_kb = rules(&["allow with-interface 03:01:01"]);
    assert_eq!(
        after_rules(&devices, &allow_kb, DeviceTarget::Block, 0),
        None
    );
    // No input devices at all.
    assert_eq!(
        after_rules(&[flash_drive(1)], &[], DeviceTarget::Block, 0),
        None
    );
    assert_eq!(after_rules(&[], &[], DeviceTarget::Block, 0), None);
}

#[test]
fn a_condition_makes_the_lockout_only_possible() {
    let devices = [keyboard(1)];
    let timed = rules(&["allow if localtime(8:00-17:00)"]);
    let lockout = after_rules(&devices, &timed, DeviceTarget::Block, 0).expect("maybe locked out");
    assert_eq!(lockout.certainty, Certainty::Possible);
    assert_eq!(lockout.devices[0].fate, Fate::Unsure);
    // A second keyboard that is certain to stay settles it.
    let both = [keyboard(1), mouse(2)];
    let rules = rules(&["allow with-interface 03:01:02", "allow if random"]);
    assert_eq!(after_rules(&both, &rules, DeviceTarget::Block, 0), None);
}

#[test]
fn a_keyboard_behind_a_hub_the_rules_block_is_lost() {
    let devices = [hub(1), behind_hub(keyboard(2), 1), root_hub(9)];
    let keyboard_only = rules(&["allow id 046d:c31c"]);
    let lockout =
        after_rules(&devices, &keyboard_only, DeviceTarget::Block, 0).expect("locked out");
    assert_eq!(lockout.certainty, Certainty::Certain);
    assert_eq!(lockout.when, When::Reenumeration);
    assert_eq!(
        lockout.devices,
        [AtRisk {
            device: DeviceHandle(2),
            fate: Fate::Lost
        }]
    );
    // With a rule for the hub the keyboard is reached.
    let both = rules(&["allow id 046d:c31c", "allow id 05e3:0610"]);
    assert_eq!(after_rules(&devices, &both, DeviceTarget::Block, 0), None);
    // A keyboard on another port keeps the machine usable.
    let devices = [hub(1), behind_hub(keyboard(2), 1), keyboard(3), root_hub(9)];
    assert_eq!(
        after_rules(&devices, &keyboard_only, DeviceTarget::Block, 0),
        None
    );
}

// The daemon keeps a controller that is there when it starts (`PresentControllerPolicy=keep`),
// whatever the rules say about it.
#[test]
fn a_root_hub_without_a_rule_takes_nothing_with_it() {
    let devices = [root_hub(1), keyboard(2)];
    let keyboard_only = rules(&["allow id 046d:c31c"]);
    assert_eq!(
        fates(&devices, &keyboard_only, DeviceTarget::Block),
        [Fate::Lost, Fate::Stays]
    );
    assert_eq!(
        after_rules(&devices, &keyboard_only, DeviceTarget::Block, 0),
        None
    );
    // The same for a hub listed with no parent hash at all.
    let bare = device(
        1,
        DeviceTarget::Allow,
        "allow id 1d6b:0002 hash \"root\" with-interface 09:00:00",
    );
    assert_eq!(
        after_rules(&[bare, keyboard(2)], &keyboard_only, DeviceTarget::Block, 0),
        None
    );
}

#[test]
fn a_hub_decided_by_an_unknown_condition_makes_the_lockout_possible() {
    let devices = [hub(1), behind_hub(keyboard(2), 1), root_hub(9)];
    let timed = rules(&["allow id 046d:c31c", "allow id 05e3:0610 if random"]);
    let lockout = after_rules(&devices, &timed, DeviceTarget::Block, 0).expect("maybe locked out");
    assert_eq!(lockout.certainty, Certainty::Possible);
    assert_eq!(
        lockout.devices,
        [AtRisk {
            device: DeviceHandle(2),
            fate: Fate::Unsure
        }]
    );
    // A keyboard the rules block stays lost behind a hub that may be allowed.
    let hub_only = rules(&["allow id 05e3:0610 if random"]);
    let lockout = after_rules(&devices, &hub_only, DeviceTarget::Block, 0).expect("locked out");
    assert_eq!(lockout.certainty, Certainty::Certain);
}

#[test]
fn a_blocked_hub_anywhere_up_the_chain_counts() {
    // Listed child first: the order of the list does not matter.
    let devices = [
        behind_hub(keyboard(3), 2),
        behind_hub(hub(2), 1),
        hub(1),
        root_hub(9),
    ];
    let rules = rules(&["allow id 046d:c31c", "allow hash \"hub2\""]);
    let lockout = after_rules(&devices, &rules, DeviceTarget::Block, 0).expect("locked out");
    assert_eq!(lockout.devices.len(), 1);
    assert_eq!(lockout.devices[0].device, DeviceHandle(3));
    assert_eq!(lockout.devices[0].fate, Fate::Lost);
}

#[test]
fn blocking_the_only_keyboard_now() {
    let devices = [keyboard(1), flash_drive(2)];
    let lockout = after_blocking(&devices, &[DeviceHandle(1)], 0).expect("locked out");
    assert_eq!(lockout.when, When::Now);
    assert_eq!(lockout.certainty, Certainty::Certain);
    assert_eq!(lockout.devices[0].device, DeviceHandle(1));
    // Blocking the flash drive is harmless; so is blocking a keyboard when a mouse is left.
    assert_eq!(after_blocking(&devices, &[DeviceHandle(2)], 0), None);
    assert_eq!(
        after_blocking(&[keyboard(1), mouse(2)], &[DeviceHandle(1)], 0),
        None
    );
    assert_eq!(after_blocking(&devices, &[DeviceHandle(1)], 1), None);
    assert_eq!(after_blocking(&devices, &[DeviceHandle(99)], 0), None);
}

#[test]
fn a_device_that_is_already_blocked_is_no_input_left() {
    let mut off = mouse(2);
    off.target = DeviceTarget::Block;
    let devices = [keyboard(1), off];
    assert!(after_blocking(&devices, &[DeviceHandle(1)], 0).is_some());
}

#[test]
fn blocking_a_hub_takes_what_is_behind_it() {
    let devices = [hub(1), behind_hub(keyboard(2), 1), behind_hub(mouse(3), 1)];
    let lockout = after_blocking(&devices, &[DeviceHandle(1)], 0).expect("locked out");
    let lost: Vec<_> = lockout.devices.iter().map(|d| d.device).collect();
    assert_eq!(lost, [DeviceHandle(2), DeviceHandle(3)]);
    // A keyboard directly on the root hub stays.
    let devices = [hub(1), behind_hub(keyboard(2), 1), mouse(3)];
    assert_eq!(after_blocking(&devices, &[DeviceHandle(1)], 0), None);
}

#[test]
fn blocking_follows_a_chain_of_hubs() {
    let devices = [hub(1), behind_hub(hub(2), 1), behind_hub(keyboard(3), 2)];
    let lockout = after_blocking(&devices, &[DeviceHandle(1)], 0).expect("locked out");
    assert_eq!(lockout.devices.len(), 1);
    assert_eq!(lockout.devices[0].device, DeviceHandle(3));
}

#[test]
fn locked_style_check_over_the_fake_daemon() {
    let daemon = FakeDaemon::new();
    let kb = daemon.plug(PluggedDevice::new(0x046d, 0xc31c, "Keyboard"));
    let mut drive = PluggedDevice::new(0x0781, 0x5581, "Flash Drive");
    drive.interfaces = vec![InterfaceType::Protocol(8, 6, 80)];
    let drive = daemon.plug(drive);
    block_on(async {
        for handle in [kb, drive] {
            daemon
                .apply_device_policy(handle, DeviceTarget::Allow, false)
                .await
                .expect("allowed");
        }
        let connected = daemon
            .list_devices(&Rule::new(Target::Match))
            .await
            .expect("listed");
        assert_eq!(connected.len(), 2);

        // The policy the daemon holds does not allow the keyboard: re-plugging it would block it.
        let held: Vec<Rule> = daemon
            .list_rules(None)
            .await
            .expect("listed")
            .into_iter()
            .map(|r| r.rule)
            .collect();
        let lockout = after_rules(&connected, &held, DeviceTarget::Block, 0).expect("locked out");
        assert_eq!(lockout.devices.len(), 1);
        assert_eq!(lockout.devices[0].device, kb);

        // A rule set that allows HID leaves it alone.
        let hid = rules(&["allow with-interface 03:*:*"]);
        assert_eq!(after_rules(&connected, &hid, DeviceTarget::Block, 0), None);

        // The device rules the daemon makes for a permanent allow keep it too.
        daemon
            .apply_device_policy(kb, DeviceTarget::Allow, true)
            .await
            .expect("allowed for good");
        let held: Vec<Rule> = daemon
            .list_rules(None)
            .await
            .expect("listed")
            .into_iter()
            .map(|r| r.rule)
            .collect();
        assert_eq!(after_rules(&connected, &held, DeviceTarget::Block, 0), None);

        assert!(after_blocking(&connected, &[kb], 0).is_some());
    });
}
