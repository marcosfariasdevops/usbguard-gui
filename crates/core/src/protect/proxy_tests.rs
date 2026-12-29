//! Every method of the proxies, called against a peer that keeps what came and answers with an
//! error: the member, its signature, where it went and its flags. They are the signatures and flags
//! the calls had before the proxies (#283): none of the Helper's calls has `NO_AUTO_START`, since a call starts it, and only
//! those that may prompt carry `ALLOW_INTERACTIVE_AUTH` (ADR 0019).

use futures_executor::block_on;
use zbus::message::Flags;

use super::*;
use crate::protect::{BUS_NAME, INTERFACE, OBJECT_PATH};
use crate::recorder::{named, peer, record};

#[test]
fn only_the_helper_s_calls_that_may_prompt_allow_interactive_authorization() {
    let (server, client) = peer();
    let helper = block_on(helper(&client)).unwrap();
    let at = (BUS_NAME, OBJECT_PATH, INTERFACE);
    let rules = vec!["allow".to_owned()];
    let seen = [
        record(
            &server,
            at,
            helper.set_parameter("ImplicitPolicyTarget", "block"),
        ),
        record(&server, at, helper.block_device(1)),
        record(
            &server,
            at,
            helper.apply_rules("x", &rules, &rules, 0, false),
        ),
        record(
            &server,
            at,
            helper.apply_preset("x", &rules, &rules, 0, false),
        ),
        record(&server, at, helper.read_state()),
        record(&server, at, helper.pause(5)),
        record(&server, at, helper.check_paused(true)),
        record(&server, at, helper.end_paused()),
        record(&server, at, helper.lock_for_screen()),
        record(&server, at, helper.unlock_for_screen()),
        record(&server, at, helper.settle()),
        record(&server, at, helper.set_active_preset("x")),
        record(&server, at, helper.list_presets()),
        record(&server, at, helper.read_preset("x")),
        record(&server, at, helper.save_preset("", "x", "allow")),
        record(&server, at, helper.rename_preset("x", "y")),
        record(&server, at, helper.delete_preset("x")),
    ];
    let (none, prompt) = (Flags::empty(), Flags::ALLOW_INTERACTIVE_AUTH);
    let wanted = [
        ("SetParameter", "(ss)", none),
        ("BlockDevice", "u", none),
        ("ApplyRules", "(sasasub)", prompt),
        ("ApplyPreset", "(sasasub)", prompt),
        ("ReadState", "", none),
        ("Pause", "u", prompt),
        ("CheckPaused", "b", none),
        ("EndPaused", "", none),
        ("LockForScreen", "", none),
        ("UnlockForScreen", "", none),
        ("Settle", "", none),
        ("SetActivePreset", "s", none),
        ("ListPresets", "", none),
        ("ReadPreset", "s", none),
        ("SavePreset", "(sss)", prompt),
        ("RenamePreset", "(ss)", prompt),
        ("DeletePreset", "s", prompt),
    ];
    assert_eq!(named(&seen), wanted);
}

#[test]
fn systemd_is_called_with_no_flags() {
    let (server, client) = peer();
    let manager = block_on(ManagerProxy::new(&client)).unwrap();
    let at = (
        "org.freedesktop.systemd1",
        "/org/freedesktop/systemd1",
        "org.freedesktop.systemd1.Manager",
    );
    let unit = "x.timer";
    let aux: Vec<(&str, Vec<(&str, Variant<'_>)>)> = Vec::new();
    let seen = [
        record(&server, at, manager.get_unit(unit)),
        record(&server, at, manager.stop_unit(unit, "replace")),
        record(&server, at, manager.reset_failed_unit(unit)),
        record(
            &server,
            at,
            manager.start_transient_unit(unit, "replace", &[], &aux),
        ),
    ];
    let none = Flags::empty();
    assert_eq!(
        named(&seen),
        [
            ("GetUnit", "s", none),
            ("StopUnit", "(ss)", none),
            ("ResetFailedUnit", "s", none),
            ("StartTransientUnit", "(ssa(sv)a(sa(sv)))", none),
        ]
    );
}
