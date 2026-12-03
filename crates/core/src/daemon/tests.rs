//! The behaviour tests, written once over [`Daemon`] and run against every implementation.
//!
//! - [`FakeDaemon`] always.
//! - [`DBusDaemon`] always, against the interfaces served on a socket pair by `peer::serve`, which
//!   is backed by a [`FakeDaemon`] and behaves like `usbguard-dbus` 1.1.3 or newer: a write without
//!   `ALLOW_INTERACTIVE_AUTHORIZATION` is denied. That exercises the real client code (wire
//!   types, flags, error mapping) without a daemon.
//! - The real daemon, read-only, when `USBGUARD_GUI_REAL_DAEMON=1` is set and `org.usbguard1` has an
//!   owner on the system bus; skipped (with a note) otherwise.

mod peer;

use futures_executor::block_on;
use futures_util::{FutureExt, StreamExt};

use super::*;
use crate::rule::{AttributeKind, InterfaceType, parse_rule};

fn rule(text: &str) -> Rule {
    parse_rule(text).unwrap_or_else(|e| panic!("{text}: {e}"))
}

fn keyboard() -> PluggedDevice {
    PluggedDevice::new(0x046d, 0xc31c, "Keyboard")
}

fn flash_drive() -> PluggedDevice {
    let mut device = PluggedDevice::new(0x0781, 0x5581, "Flash Drive");
    device.serial = "0123456789".to_owned();
    device.interfaces = vec![InterfaceType::Protocol(8, 6, 80)];
    device
}

fn drain(events: &mut Events) -> Vec<Event> {
    let mut seen = Vec::new();
    while let Some(Some(event)) = events.next().now_or_never() {
        seen.push(event);
    }
    seen
}

// -- Behaviour every implementation has, read-only so the real daemon can run it --

async fn read_only_behaviour<D: Daemon>(d: &D) {
    let all = d.list_devices(&rule("match")).await.unwrap();
    let allowed = d.list_devices(&rule("allow")).await.unwrap();
    let blocked = d.list_devices(&rule("block")).await.unwrap();
    let not_rejected = all
        .iter()
        .filter(|x| x.target != DeviceTarget::Reject)
        .count();
    assert_eq!(allowed.len() + blocked.len(), not_rejected);
    assert!(allowed.iter().all(|x| x.target == DeviceTarget::Allow));
    assert!(blocked.iter().all(|x| x.target == DeviceTarget::Block));
    for device in &all {
        assert_eq!(device.rule.target(), device.target.target());
        assert!(device.rule.attribute(AttributeKind::Id).is_some());
    }
    let mut handles: Vec<_> = all.iter().map(|x| x.handle).collect();
    handles.sort();
    handles.dedup();
    assert_eq!(handles.len(), all.len(), "device handles are unique");
    assert!(matches!(
        d.list_devices(&rule("reject")).await,
        Err(Error::Refused(_))
    ));

    let rules = d.list_rules(None).await.unwrap();
    let mut ids: Vec<_> = rules.iter().map(|x| x.id).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), rules.len(), "rule ids are unique");
    assert_eq!(
        d.list_rules(Some("no-such-label-4f2a"))
            .await
            .unwrap()
            .len(),
        0
    );

    let lines = d.list_rule_lines(None).await.unwrap();
    assert_eq!(lines.len(), rules.len(), "every rule is also a line");
    for (line, rule) in lines.iter().zip(&rules) {
        assert_eq!(line.id, rule.id);
        assert_eq!(line.rule.as_ref(), Ok(&rule.rule));
    }

    d.get_parameter(ParameterName::InsertedDevicePolicy)
        .await
        .unwrap();
    d.get_parameter(ParameterName::ImplicitPolicyTarget)
        .await
        .unwrap();
}

/// A rule this client cannot read is listed as text, in both implementations, and can be removed.
async fn unparsed_behaviour<D: Daemon>(d: &D) {
    let lines = d.list_rule_lines(None).await.unwrap();
    assert_eq!(lines.len(), 2);
    assert!(lines[0].rule.is_ok());
    assert_eq!(lines[1].text, "allow frobnicate 3");
    assert!(lines[1].rule.is_err());
    d.remove_rule(lines[1].id).await.unwrap();
    assert_eq!(d.list_rule_lines(None).await.unwrap().len(), 1);
}

/// Changes the policy; only for implementations that are ours to change.
#[expect(
    clippy::cognitive_complexity,
    reason = "one scripted scenario, read top to bottom"
)]
async fn write_behaviour<D: Daemon>(d: &D) {
    let a = d
        .append_rule(
            &rule("allow id 1111:2222 label \"t\""),
            Position::Last,
            true,
        )
        .await
        .unwrap();
    let c = d
        .append_rule(&rule("reject id 5555:6666"), Position::Last, true)
        .await
        .unwrap();
    let b = d
        .append_rule(
            &rule("block id 3333:4444 label \"t\""),
            Position::After(a),
            true,
        )
        .await
        .unwrap();
    let order: Vec<_> = d
        .list_rules(None)
        .await
        .unwrap()
        .iter()
        .map(|x| x.id)
        .collect();
    assert_eq!(order, [a, b, c]);
    let labelled: Vec<_> = d
        .list_rules(Some("t"))
        .await
        .unwrap()
        .iter()
        .map(|x| x.id)
        .collect();
    assert_eq!(labelled, [a, b]);
    let listed = d.list_rules(None).await.unwrap();
    assert_eq!(listed[1].rule, rule("block id 3333:4444 label \"t\""));

    assert!(matches!(
        d.append_rule(&rule("allow"), Position::After(RuleId(4_000_000)), true)
            .await,
        Err(Error::Refused(_))
    ));
    for id in [a, b, c] {
        d.remove_rule(id).await.unwrap();
    }
    assert!(matches!(d.remove_rule(a).await, Err(Error::Refused(_))));
    assert_eq!(d.list_rules(None).await.unwrap().len(), 0);

    let first = Parameter::InsertedDevicePolicy(InsertedDevicePolicy::Block);
    let before = d
        .get_parameter(ParameterName::InsertedDevicePolicy)
        .await
        .unwrap();
    assert_eq!(d.set_parameter(first).await.unwrap(), before);
    assert_eq!(
        d.get_parameter(ParameterName::InsertedDevicePolicy)
            .await
            .unwrap(),
        first
    );
    assert_eq!(d.set_parameter(before).await.unwrap(), first);
    let implicit = Parameter::ImplicitPolicyTarget(DeviceTarget::Reject);
    let before = d
        .get_parameter(ParameterName::ImplicitPolicyTarget)
        .await
        .unwrap();
    assert_eq!(d.set_parameter(implicit).await.unwrap(), before);
    d.set_parameter(before).await.unwrap();

    let unknown = DeviceHandle(4_000_000);
    assert!(matches!(
        d.apply_device_policy(unknown, DeviceTarget::Allow, false)
            .await,
        Err(Error::Refused(_))
    ));
}

/// Device changes, on a daemon that has a keyboard and a flash drive plugged in.
async fn device_behaviour<D: Daemon>(d: &D) {
    let all = d.list_devices(&rule("match")).await.unwrap();
    assert_eq!(all.len(), 2);
    assert!(all.iter().all(|x| x.target == DeviceTarget::Block));
    let drive = d
        .list_devices(&rule("match with-interface one-of { 08:*:* }"))
        .await
        .unwrap();
    assert_eq!(drive.len(), 1);
    assert_eq!(
        drive[0].rule.attribute(AttributeKind::Serial),
        flash_drive_rule().attribute(AttributeKind::Serial)
    );
    let none_of = d
        .list_devices(&rule("match with-interface none-of { 08:*:* }"))
        .await
        .unwrap();
    assert_eq!(none_of.len(), 1);

    let id = d
        .apply_device_policy(drive[0].handle, DeviceTarget::Allow, false)
        .await
        .unwrap();
    assert_eq!(id, None, "a temporary decision has no rule");
    let allowed = d.list_devices(&rule("allow")).await.unwrap();
    assert_eq!(allowed.len(), 1);
    assert_eq!(allowed[0].handle, drive[0].handle);
    assert_eq!(d.list_rules(None).await.unwrap().len(), 0);

    let id = d
        .apply_device_policy(drive[0].handle, DeviceTarget::Allow, true)
        .await
        .unwrap()
        .expect("a permanent decision has a rule");
    let rules = d.list_rules(None).await.unwrap();
    assert_eq!(rules.len(), 1);
    assert_eq!(rules[0].id, id);
    d.remove_rule(id).await.unwrap();
}

fn flash_drive_rule() -> Rule {
    rule("allow id 0781:5581 serial \"0123456789\"")
}

fn fake_with_devices() -> FakeDaemon {
    let fake = FakeDaemon::new();
    let _ = fake.plug(keyboard());
    let _ = fake.plug(flash_drive());
    fake
}

#[test]
fn fake_follows_the_behaviour_tests() {
    block_on(async {
        let fake = fake_with_devices();
        read_only_behaviour(&fake).await;
        write_behaviour(&fake).await;
        device_behaviour(&fake).await;
    });
}

#[test]
fn dbus_client_follows_the_behaviour_tests() {
    block_on(async {
        let fake = fake_with_devices();
        let client = peer::connect(&fake).await.unwrap();
        read_only_behaviour(&client).await;
        write_behaviour(&client).await;
        device_behaviour(&client).await;
    });
}

#[test]
fn a_rule_that_cannot_be_parsed_is_a_line_not_an_error() {
    block_on(async {
        let build = || {
            FakeDaemon::new()
                .with_rule_file(vec![rule("block id dead:beef")])
                .with_unparsed_rule("allow frobnicate 3")
        };
        unparsed_behaviour(&build()).await;
        let fake = build();
        let client = peer::connect(&fake).await.unwrap();
        assert!(
            matches!(
                client.list_rules(None).await,
                Err(Error::Unreadable(ref u)) if u.text.contains("allow frobnicate 3")
            ),
            "list_rules stays strict: it hands out rules, not text, and names the one it cannot read"
        );
        assert_eq!(
            build().list_rules(None).await,
            client.list_rules(None).await,
            "the fake is as strict"
        );
        unparsed_behaviour(&client).await;
    });
}

// A device's name and serial are its own words, and the daemon lists them as they are (#128).
async fn odd_device_behaviour<D: Daemon>(d: &D, [keyboard, lossy, odd]: [DeviceHandle; 3]) {
    let all = d.list_devices(&rule("match")).await.unwrap();
    let of = |handle| all.iter().find(|x| x.handle == handle).expect("listed");
    assert_eq!(all.len(), 3, "every device is listed");
    assert!(of(keyboard).unreadable.is_none());

    // bytes that are not UTF-8 read with loss and go back to the daemon as they came
    assert!(of(lossy).unreadable.is_none());
    assert_eq!(
        of(lossy).rule.to_string(),
        r#"block id 1234:5678 serial "\xfe" name "\xff" hash "h""#
    );

    // one this client cannot read keeps its handle, its state and the daemon's words
    assert_eq!(of(odd).target, DeviceTarget::Block);
    assert_eq!(
        of(odd).unreadable.as_deref(),
        Some("block id 1234:5679 frobnicate 3")
    );
    assert_eq!(of(odd).rule.to_string(), "block if false");
    let refused = readable(all.clone()).unwrap_err();
    assert!(
        matches!(&refused, Error::Unreadable(u) if u.text.contains("block id 1234:5679 frobnicate 3")),
        "{refused:?}"
    );
    assert_eq!(readable(vec![of(keyboard).clone()]).unwrap().len(), 1);
}

#[test]
fn one_device_that_cannot_be_read_does_not_hide_the_others() {
    block_on(async {
        let build = || {
            let fake = FakeDaemon::new();
            let handles = [
                fake.plug(keyboard()),
                fake.plug_described(r#"id 1234:5678 serial "\xfe" name "\xff" hash "h""#),
                fake.plug_described("id 1234:5679 frobnicate 3"),
            ];
            (fake, handles)
        };
        let (fake, handles) = build();
        odd_device_behaviour(&fake, handles).await;
        let (fake, handles) = build();
        let client = peer::connect(&fake).await.unwrap();
        odd_device_behaviour(&client, handles).await;
    });
}

#[test]
fn real_daemon_read_only() {
    if std::env::var("USBGUARD_GUI_REAL_DAEMON").as_deref() != Ok("1") {
        eprintln!(
            "skipped: set USBGUARD_GUI_REAL_DAEMON=1 to run against the system's usbguard-dbus"
        );
        return;
    }
    block_on(async {
        match DBusDaemon::connect_system().await {
            Ok(real) => read_only_behaviour(&real).await,
            Err(e @ (Error::NotRunning | Error::Other(_))) => {
                eprintln!("skipped: no usbguard-dbus on the system bus ({e})");
            }
            Err(e) => panic!("the system's usbguard-dbus is unusable: {e}"),
        }
    });
}

// -- Errors, both implementations --

async fn error_behaviour<D: Daemon>(d: &D, fake: &FakeDaemon) {
    fake.fail_next(Call::AppendRule, Failure::PolkitDenied);
    assert_eq!(
        d.append_rule(&rule("allow"), Position::Last, true).await,
        Err(Error::NotAuthorized)
    );
    // Only that one call failed, and only that kind of call.
    assert_eq!(d.list_rules(None).await.unwrap().len(), 0);
    fake.fail_next(Call::RemoveRule, Failure::PolkitDenied);
    let id = d
        .append_rule(&rule("allow"), Position::Last, true)
        .await
        .unwrap();
    assert_eq!(d.remove_rule(id).await, Err(Error::NotAuthorized));
    d.remove_rule(id).await.unwrap();

    fake.fail_next(Call::ListDevices, Failure::DaemonVanished);
    assert_eq!(d.list_devices(&rule("match")).await, Err(Error::NotRunning));
    assert_eq!(d.list_rules(None).await, Err(Error::NotRunning));
    fake.start();
    assert!(d.list_rules(None).await.is_ok());
}

#[test]
fn polkit_denial_and_vanished_daemon_are_typed_errors() {
    block_on(async {
        let fake = FakeDaemon::new();
        error_behaviour(&fake, &fake).await;
        let fake = FakeDaemon::new();
        let client = peer::connect(&fake).await.unwrap();
        error_behaviour(&client, &fake).await;
    });
}

#[test]
fn a_service_without_the_interfaces_is_incompatible() {
    block_on(async {
        let fake = FakeDaemon::new();
        let result = peer::connect_partial(&fake).await;
        assert!(matches!(result, Err(Error::Incompatible(_))), "{result:?}");
    });
}

/// The client's own flags pass (every behaviour test above); these show that the served fake would
/// catch a call that lacks `NO_AUTO_START`, a write that lacks `ALLOW_INTERACTIVE_AUTH` and a read
/// that carries it.
#[test]
fn the_served_daemon_refuses_a_call_with_the_wrong_flags() {
    use zbus::proxy::MethodFlags;
    block_on(async {
        let fake = FakeDaemon::new();
        let conn = peer::serve(&fake, true).await.unwrap();
        let read = |flags| {
            call_on::<_, String>(
                &conn,
                "org.usbguard1",
                "/org/usbguard1",
                "org.usbguard1",
                "getParameter",
                flags,
                &("InsertedDevicePolicy",),
            )
        };
        assert!(read(MethodFlags::NO_AUTO_START).await.is_ok());
        assert!(matches!(
            read(MethodFlags::empty()).await,
            Err(Error::Refused(m)) if m.contains("NO_AUTO_START")
        ));
        assert!(matches!(
            read(MethodFlags::NO_AUTO_START | MethodFlags::ALLOW_INTERACTIVE_AUTH).await,
            Err(Error::Refused(m)) if m.contains("interactive")
        ));
        let write = |flags| {
            call_on::<_, u32>(
                &conn,
                "org.usbguard1",
                "/org/usbguard1/Policy",
                "org.usbguard.Policy1",
                "appendRule",
                flags,
                &("allow", u32::MAX - 2, true),
            )
        };
        assert_eq!(
            write(MethodFlags::NO_AUTO_START).await,
            Err(Error::NotAuthorized)
        );
        assert!(matches!(
            write(MethodFlags::ALLOW_INTERACTIVE_AUTH).await,
            Err(Error::Refused(m)) if m.contains("NO_AUTO_START")
        ));
        assert!(
            write(MethodFlags::NO_AUTO_START | MethodFlags::ALLOW_INTERACTIVE_AUTH)
                .await
                .is_ok()
        );
    });
}

// -- What only the fake promises --

/// A root hub as `usbguard list-devices` 1.1.4 printed it on a machine (after the `4: `): the
/// attribute order, a parent hash although no USB device is its parent, and a connect type that is
/// printed empty.
const REAL_ROOT_HUB: &str = "allow id 1d6b:0002 serial \"0000:02:00.0\" name \"xHCI Host Controller\" hash \"4+i1fOQzh6/CdbdfiwrmdTYf8TLnLkUDuN34mexLwrg=\" parent-hash \"tk91ejILTHC5XDTNeLGOAJfLza0VBAHXIC3JuPVFJxY=\" via-port \"usb1\" with-interface 09:00:00 with-connect-type \"\"";

fn real_root_hub() -> PluggedDevice {
    PluggedDevice {
        vendor: 0x1d6b,
        product: 0x0002,
        name: "xHCI Host Controller".to_owned(),
        serial: "0000:02:00.0".to_owned(),
        hash: "4+i1fOQzh6/CdbdfiwrmdTYf8TLnLkUDuN34mexLwrg=".to_owned(),
        parent_hash: "tk91ejILTHC5XDTNeLGOAJfLza0VBAHXIC3JuPVFJxY=".to_owned(),
        port: "usb1".to_owned(),
        interfaces: vec![InterfaceType::Protocol(9, 0, 0)],
        connect_type: String::new(),
    }
}

#[test]
fn a_device_is_listed_as_usbguard_prints_it() {
    block_on(async {
        let fake = FakeDaemon::new();
        let hub = fake.plug(real_root_hub());
        fake.apply_device_policy(hub, DeviceTarget::Allow, false)
            .await
            .unwrap();
        let listed = fake.list_devices(&rule("match")).await.unwrap();
        assert_eq!(listed[0].rule.to_string(), REAL_ROOT_HUB);
        assert_eq!(listed[0].rule, rule(REAL_ROOT_HUB));
    });
}

#[test]
fn a_device_with_no_serial_and_no_name_is_listed_with_empty_ones() {
    block_on(async {
        // the machine above has no such device: `DevicePrivate::getDeviceRule` sets both whatever
        // their value and `RulePrivate::toString` prints every attribute that is set
        let fake = FakeDaemon::new();
        let mut mouse = PluggedDevice::new(0x046d, 0xc077, "");
        mouse.hash = "m".to_owned();
        mouse.parent_hash = "p".to_owned();
        mouse.port = "1-2".to_owned();
        mouse.interfaces = vec![InterfaceType::Protocol(3, 1, 2)];
        let _ = fake.plug(mouse);
        let listed = fake.list_devices(&rule("match")).await.unwrap();
        assert_eq!(
            listed[0].rule.to_string(),
            "block id 046d:c077 serial \"\" name \"\" hash \"m\" parent-hash \"p\" via-port \"1-2\" with-interface 03:01:02 with-connect-type \"hotplug\""
        );
        // a rule that asks for no serial finds it, one that asks for a serial does not
        let found = |query: &'static str| {
            let fake = fake.clone();
            async move { fake.list_devices(&rule(query)).await.unwrap().len() }
        };
        assert_eq!(found("match serial \"\"").await, 1);
        assert_eq!(found("match serial \"A1\"").await, 0);
        assert_eq!(
            found("match name \"\" with-connect-type \"hotplug\"").await,
            1
        );
    });
}

#[test]
fn appending_a_rule_does_not_reevaluate_connected_devices() {
    block_on(async {
        let fake = FakeDaemon::new();
        let handle = fake.plug(keyboard());
        fake.append_rule(&rule("allow id 046d:c31c"), Position::Last, false)
            .await
            .unwrap();
        assert_eq!(fake.list_devices(&rule("allow")).await.unwrap().len(), 0);
        let next = fake.plug(PluggedDevice::new(0x046d, 0xc31c, "Keyboard 2"));
        let allowed = fake.list_devices(&rule("allow")).await.unwrap();
        assert_eq!(allowed.len(), 1);
        assert_eq!(allowed[0].handle, next);
        assert_ne!(next, handle);
    });
}

#[test]
fn permanent_allow_upserts_a_rule_with_parent_hash_and_no_port() {
    block_on(async {
        let fake = FakeDaemon::new();
        let handle = fake.plug(keyboard());
        let id = fake
            .apply_device_policy(handle, DeviceTarget::Allow, true)
            .await
            .unwrap()
            .unwrap();
        let rules = fake.list_rules(None).await.unwrap();
        assert_eq!(rules.len(), 1);
        let allow = &rules[0].rule;
        assert_eq!(rules[0].id, id);
        assert_eq!(allow.target(), Target::Allow);
        assert!(allow.attribute(AttributeKind::ParentHash).is_some());
        assert!(allow.attribute(AttributeKind::ViaPort).is_none());
        assert_eq!(fake.save_count(), 1);
        assert_eq!(fake.rule_file(), std::slice::from_ref(allow));

        // Deciding again rewrites the same rule; a block is port and parent agnostic.
        let again = fake
            .apply_device_policy(handle, DeviceTarget::Block, true)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(again, id);
        let rules = fake.list_rules(None).await.unwrap();
        assert_eq!(rules.len(), 1);
        assert_eq!(rules[0].rule.target(), Target::Block);
        assert!(rules[0].rule.attribute(AttributeKind::ParentHash).is_none());
        assert_eq!(fake.save_count(), 2);
    });
}

#[test]
fn the_port_is_only_in_the_rule_with_device_rules_with_port() {
    block_on(async {
        let fake = FakeDaemon::new().with_device_rules_with_port(true);
        let handle = fake.plug(keyboard());
        fake.apply_device_policy(handle, DeviceTarget::Allow, true)
            .await
            .unwrap();
        let rules = fake.list_rules(None).await.unwrap();
        assert!(rules[0].rule.attribute(AttributeKind::ViaPort).is_some());
        assert!(rules[0].rule.attribute(AttributeKind::ParentHash).is_some());
    });
}

#[test]
fn upsert_rewrites_a_broad_rule_and_refuses_when_several_match() {
    block_on(async {
        // A catch-all rule matches every device, so the permanent decision overwrites it.
        let fake = FakeDaemon::new().with_rule_file(vec![rule("allow")]);
        let handle = fake.plug(keyboard());
        let id = fake
            .apply_device_policy(handle, DeviceTarget::Block, true)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(id, RuleId(1));
        assert_eq!(fake.list_rules(None).await.unwrap().len(), 1);

        let fake = FakeDaemon::new().with_rule_file(vec![rule("allow id 046d:*"), rule("block")]);
        let handle = fake.plug(keyboard());
        assert!(matches!(
            fake.apply_device_policy(handle, DeviceTarget::Allow, true)
                .await,
            Err(Error::Refused(_))
        ));
        assert_eq!(fake.save_count(), 0);
    });
}

#[test]
fn only_permanent_appends_and_removals_save_the_rule_file() {
    block_on(async {
        let fake = FakeDaemon::new();
        let temporary = fake
            .append_rule(&rule("allow id 0001:0002"), Position::Last, true)
            .await
            .unwrap();
        assert_eq!(fake.save_count(), 0);
        let kept = fake
            .append_rule(&rule("block id 0003:0004"), Position::Last, false)
            .await
            .unwrap();
        assert_eq!(fake.save_count(), 1);
        // The save writes the whole policy, temporary rules included, as the daemon does.
        assert_eq!(fake.rule_file().len(), 2);
        fake.remove_rule(temporary).await.unwrap();
        assert_eq!(fake.save_count(), 2);
        assert_eq!(fake.rule_file(), [rule("block id 0003:0004")]);
        assert_ne!(kept, temporary);
    });
}

// `RuleSet::getFirstMatchingRule` returns the first rule that applies, whatever its target, and
// `applyDevicePolicy` then throws on `match` and `device`: `processDeviceInsertion` rejects the
// device.
#[test]
fn a_match_or_device_rule_that_applies_first_rejects_an_inserted_device() {
    block_on(async {
        for first in ["match id 046d:*", "device id 046d:c31c"] {
            let fake =
                FakeDaemon::new().with_rule_file(vec![rule(first), rule("allow id 046d:c31c")]);
            let handle = fake.plug(keyboard());
            let listed = fake.list_devices(&rule("match")).await.unwrap();
            assert_eq!(listed.len(), 1);
            assert_eq!(listed[0].handle, handle);
            assert_eq!(listed[0].target, DeviceTarget::Reject, "{first}");
        }
        // One that does not apply is passed over.
        let fake = FakeDaemon::new()
            .with_rule_file(vec![rule("match id 1234:*"), rule("allow id 046d:c31c")]);
        let _ = fake.plug(keyboard());
        let listed = fake.list_devices(&rule("match")).await.unwrap();
        assert_eq!(listed[0].target, DeviceTarget::Allow);
    });
}

#[test]
fn inserting_a_device_applies_the_policy_and_says_so() {
    block_on(async {
        let fake = FakeDaemon::new().with_rule_file(vec![rule("allow id 046d:c31c")]);
        let mut events = fake.events().await.unwrap();
        let known = fake.plug(keyboard());
        let unknown = fake.plug(flash_drive());
        let seen = drain(&mut events);
        let kinds: Vec<_> = seen
            .iter()
            .map(|e| match e {
                Event::DevicePresenceChanged {
                    device, presence, ..
                } => ("presence", *device, format!("{presence:?}")),
                Event::DevicePolicyChanged {
                    device,
                    new,
                    matched,
                    ..
                } => ("changed", *device, format!("{new:?} {matched:?}")),
                Event::DevicePolicyApplied {
                    device,
                    target,
                    matched,
                    ..
                } => ("applied", *device, format!("{target:?} {matched:?}")),
                other => panic!("unexpected {other:?}"),
            })
            .collect();
        assert_eq!(
            kinds,
            [
                ("presence", known, "Insert".to_owned()),
                ("changed", known, "Allow Rule(RuleId(1))".to_owned()),
                ("applied", known, "Allow Rule(RuleId(1))".to_owned()),
                ("presence", unknown, "Insert".to_owned()),
                ("changed", unknown, "Block Implicit".to_owned()),
                ("applied", unknown, "Block Implicit".to_owned()),
            ]
        );
        // Deciding what is already decided: applied, but not changed.
        fake.apply_device_policy(known, DeviceTarget::Allow, false)
            .await
            .unwrap();
        let seen = drain(&mut events);
        assert!(matches!(
            seen[..],
            [Event::DevicePolicyApplied {
                matched: MatchedRule::None,
                ..
            }]
        ));
        fake.unplug(known);
        assert!(matches!(
            drain(&mut events)[..],
            [Event::DevicePresenceChanged {
                presence: Presence::Remove,
                ..
            }]
        ));
    });
}

#[test]
fn set_parameter_announces_the_change() {
    block_on(async {
        let fake = FakeDaemon::new();
        let mut events = fake.events().await.unwrap();
        fake.set_parameter(Parameter::ImplicitPolicyTarget(DeviceTarget::Allow))
            .await
            .unwrap();
        assert_eq!(
            drain(&mut events),
            [Event::ParameterChanged {
                name: "ImplicitPolicyTarget".to_owned(),
                old: "block".to_owned(),
                new: "allow".to_owned(),
            }]
        );
    });
}

#[test]
fn a_restart_reports_the_owner_change_and_renumbers_everything() {
    block_on(async {
        let fake = FakeDaemon::new();
        let before = fake.plug(keyboard());
        fake.apply_device_policy(before, DeviceTarget::Allow, true)
            .await
            .unwrap();
        fake.append_rule(&rule("block id 0009:0009"), Position::Last, true)
            .await
            .unwrap();
        let mut events = fake.events().await.unwrap();

        fake.stop();
        assert_eq!(fake.list_rules(None).await, Err(Error::NotRunning));
        assert_eq!(fake.events().await.err(), Some(Error::NotRunning));
        fake.start();
        assert_eq!(
            drain(&mut events),
            [Event::DaemonStopped, Event::DaemonStarted]
        );

        let after = fake.list_devices(&rule("match")).await.unwrap();
        assert_eq!(after.len(), 1);
        assert!(after[0].handle > before, "ids are never reused");
        assert_eq!(
            after[0].target,
            DeviceTarget::Allow,
            "the saved rule allowed it again"
        );
        assert!(matches!(
            fake.apply_device_policy(before, DeviceTarget::Block, false)
                .await,
            Err(Error::Refused(_))
        ));
        let rules = fake.list_rules(None).await.unwrap();
        assert_eq!(rules.len(), 1, "the temporary rule is gone");
        assert_eq!(rules[0].id, RuleId(1));
    });
}
