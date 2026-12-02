use futures_executor::block_on;

use super::*;
use crate::daemon::{DeviceTarget, FakeDaemon, PluggedDevice, Position};
use crate::rule::{InterfaceType, parse_rule};

fn rule(text: &str) -> Rule {
    parse_rule(text).unwrap_or_else(|e| panic!("{text}: {e}"))
}

/// A device as `listDevices` shows it, from a rule string in the daemon's form.
fn device(handle: u32, text: &str) -> Device {
    Device {
        handle: DeviceHandle(handle),
        target: DeviceTarget::Block,
        rule: rule(text),
        unreadable: None,
    }
}

// Rules as 1.1.x prints them for a laptop: a hub, a keyboard with a serial, a webcam, a stick.
const ROOT_HUB: &str = "allow id 1d6b:0002 serial \"0000:00:14.0\" name \"xHCI Host Controller\" hash \"Zx1\" parent-hash \"Kq0\" via-port \"usb1\" with-interface 09:00:00 with-connect-type \"unknown\"";
const KEYBOARD: &str = "block id 046d:c31c serial \"A1B2\" name \"USB Keyboard\" hash \"H1\" parent-hash \"P1\" via-port \"1-2\" with-interface { 03:01:01 03:00:00 } with-connect-type \"hotplug\"";
const WEBCAM: &str = "allow id 0c45:671f name \"Integrated Camera\" hash \"W1\" parent-hash \"P1\" via-port \"1-5\" with-interface { 0e:01:00 0e:02:00 } with-connect-type \"hardwired\" # camera";
const TWIN_A: &str = "block id 1234:5678 name \"Token\" hash \"T1\" parent-hash \"P1\" via-port \"1-3\" with-interface 03:01:01 with-connect-type \"hotplug\"";
const TWIN_B: &str = "block id 1234:5678 name \"Token\" hash \"T1\" parent-hash \"P2\" via-port \"2-1.4\" with-interface 03:01:01 with-connect-type \"hotplug\"";

// A mouse with no serial: the daemon prints the attribute all the same.
const MOUSE: &str = "block id 046d:c077 serial \"\" name \"USB Optical Mouse\" hash \"M1\" parent-hash \"P1\" via-port \"1-4\" with-interface 03:01:02 with-connect-type \"hotplug\"";

fn laptop() -> Vec<Device> {
    vec![
        device(1, ROOT_HUB),
        device(2, KEYBOARD),
        device(3, WEBCAM),
        device(4, TWIN_A),
        device(5, TWIN_B),
    ]
}

#[test]
fn the_default_rule_allows_and_has_no_parent_hash_but_keeps_the_interfaces() {
    let (r, scope) = rule_for(&device(2, KEYBOARD), Options::default());
    assert_eq!(
        r.to_string(),
        "allow id 046d:c31c serial \"A1B2\" name \"USB Keyboard\" hash \"H1\" with-interface { 03:01:01 03:00:00 } with-connect-type \"hotplug\""
    );
    assert_eq!(scope, Scope::ThisUnit);
}

#[test]
fn a_device_without_a_serial_is_tied_to_its_port_by_default() {
    let (r, scope) = rule_for(&device(3, WEBCAM), Options::default());
    assert_eq!(
        r.to_string(),
        "allow id 0c45:671f name \"Integrated Camera\" hash \"W1\" via-port \"1-5\" with-interface { 0e:01:00 0e:02:00 } with-connect-type \"hardwired\""
    );
    assert_eq!(scope, Scope::ThisPort);
}

#[test]
fn an_empty_serial_is_no_serial() {
    let (r, scope) = rule_for(&device(6, MOUSE), Options::default());
    assert_eq!(
        r.to_string(),
        "allow id 046d:c077 serial \"\" name \"USB Optical Mouse\" hash \"M1\" via-port \"1-4\" with-interface 03:01:02 with-connect-type \"hotplug\""
    );
    assert_eq!(scope, Scope::ThisPort);

    let never = Options {
        via_port: ViaPort::Never,
    };
    let (r, scope) = rule_for(&device(6, MOUSE), never);
    assert!(r.attribute(AttributeKind::ViaPort).is_none());
    assert_eq!(scope, Scope::AnyOfModel);

    assert!(!has_serial(&rule("allow id 046d:c077")));
    assert!(!has_serial(&rule("allow serial \"\"")));
    assert!(has_serial(&rule("allow serial one-of { \"\" \"A1\" }")));
}

#[test]
fn via_port_always_adds_the_port_to_a_unit_with_a_serial() {
    let options = Options {
        via_port: ViaPort::Always,
    };
    let (r, scope) = rule_for(&device(2, KEYBOARD), options);
    assert!(r.to_string().contains("via-port \"1-2\""));
    assert_eq!(scope, Scope::ThisUnit);
}

#[test]
fn via_port_never_makes_a_serial_less_device_match_its_whole_model() {
    let options = Options {
        via_port: ViaPort::Never,
    };
    let (r, scope) = rule_for(&device(3, WEBCAM), options);
    assert!(!r.to_string().contains("via-port"));
    assert_eq!(scope, Scope::AnyOfModel);
}

#[test]
fn the_target_is_allow_whatever_the_device_state_and_the_comment_is_dropped() {
    let (r, _) = rule_for(&device(3, WEBCAM), Options::default());
    assert_eq!(r.target(), Target::Allow);
    assert_eq!(r.comment(), None);
    let (r, _) = rule_for(&device(2, KEYBOARD), Options::default());
    assert_eq!(r.target(), Target::Allow);
}

#[test]
fn identical_twins_get_one_rule_per_port_by_default() {
    let out = generate_from(&laptop(), Options::default());
    assert_eq!(out.len(), 5);
    let twins: Vec<_> = out
        .iter()
        .filter(|g| g.rule.to_string().contains("Token"))
        .collect();
    assert_eq!(twins.len(), 2);
    assert_ne!(twins[0].rule, twins[1].rule);
}

#[test]
fn identical_twins_without_a_port_collapse_to_one_any_of_model_rule() {
    let out = generate_from(
        &laptop(),
        Options {
            via_port: ViaPort::Never,
        },
    );
    let twin = out
        .iter()
        .find(|g| g.scope == Scope::AnyOfModel && g.rule.to_string().contains("Token"))
        .expect("the twins' rule");
    assert_eq!(twin.devices, vec![DeviceHandle(4), DeviceHandle(5)]);
    assert_eq!(out.len(), 4);
}

#[test]
fn every_generated_rule_parses_back_to_itself() {
    for options in [ViaPort::WhenNoSerial, ViaPort::Always, ViaPort::Never] {
        for g in generate_from(&laptop(), Options { via_port: options }) {
            assert_eq!(parse_rule(&g.rule.to_string()).as_ref(), Ok(&g.rule));
            assert!(g.rule.attribute(AttributeKind::WithInterface).is_some());
            assert!(g.rule.attribute(AttributeKind::ParentHash).is_none());
        }
    }
}

#[test]
fn an_empty_list_generates_nothing() {
    assert_eq!(generate_from(&[], Options::default()).len(), 0);
}

fn plugged(
    vendor: u16,
    product: u16,
    name: &str,
    serial: &str,
    hash: &str,
    port: &str,
) -> PluggedDevice {
    let mut d = PluggedDevice::new(vendor, product, name);
    d.serial = serial.to_owned();
    d.hash = hash.to_owned();
    d.port = port.to_owned();
    d
}

#[test]
fn the_fake_daemon_accepts_every_generated_rule_and_then_allows_the_devices_behind_a_dock() {
    let fake = FakeDaemon::new();
    let _ = fake.plug(plugged(0x046d, 0xc31c, "USB Keyboard", "A1B2", "H1", "1-2"));
    let _ = fake.plug(plugged(0x1234, 0x5678, "Token", "", "T1", "1-3"));
    let _ = fake.plug(plugged(0x1234, 0x5678, "Token", "", "T1", "2-1"));
    let generated = block_on(generate(&fake, Options::default())).expect("generate");
    assert_eq!(generated.len(), 3);
    for g in &generated {
        block_on(fake.append_rule(&g.rule, Position::Last, false)).expect("accepted");
    }

    // The keyboard comes back behind a dock: another parent and port, same unit.
    let mut moved = plugged(0x046d, 0xc31c, "USB Keyboard", "A1B2", "H1", "3-1.2");
    moved.parent_hash = "dock".to_owned();
    let handle = fake.plug(moved);
    let listed = block_on(fake.list_devices(&Rule::new(Target::Allow))).expect("list");
    assert!(listed.iter().any(|d| d.handle == handle));

    // A third token in a port no rule names stays blocked.
    let stranger = fake.plug(plugged(0x1234, 0x5678, "Token", "", "T1", "4-4"));
    let blocked = block_on(fake.list_devices(&Rule::new(Target::Block))).expect("list");
    assert!(blocked.iter().any(|d| d.handle == stranger));
}

#[test]
fn a_device_that_later_shows_an_extra_interface_no_longer_matches() {
    let fake = FakeDaemon::new();
    let _ = fake.plug(plugged(0x0781, 0x5581, "Flash Drive", "S1", "F1", "1-4"));
    let mut drive = plugged(0x0781, 0x5581, "Flash Drive", "S1", "F1", "1-4");
    drive.interfaces = vec![InterfaceType::Protocol(8, 6, 80)];
    let one = fake.plug(drive.clone());
    fake.unplug(one);
    let generated = block_on(generate(&fake, Options::default())).expect("generate");
    for g in &generated {
        block_on(fake.append_rule(&g.rule, Position::Last, false)).expect("accepted");
    }
    drive.interfaces.push(InterfaceType::Protocol(3, 1, 1));
    let evil = fake.plug(drive);
    let blocked = block_on(fake.list_devices(&Rule::new(Target::Block))).expect("list");
    assert!(blocked.iter().any(|d| d.handle == evil));
}

#[test]
fn generate_reports_a_daemon_that_is_gone() {
    let fake = FakeDaemon::new();
    fake.stop();
    assert!(block_on(generate(&fake, Options::default())).is_err());
}
