//! Every method of the proxies, called against a peer that keeps what came and answers with an
//! error: the member, where it went and its flags. They are the flags the calls had before the
//! proxies (#283): none of the Helper's calls has `NO_AUTO_START`, since a call starts it, and only
//! those that may prompt carry `ALLOW_INTERACTIVE_AUTH` (ADR 0019).

use std::os::unix::net::UnixStream;

use futures_executor::block_on;
use futures_util::StreamExt;
use zbus::message::Flags;
use zbus::{Connection, MessageStream, connection};

use super::*;
use crate::protect::{BUS_NAME, INTERFACE, OBJECT_PATH};

/// A peer that serves nothing and the client end.
fn peer() -> (Connection, Connection) {
    let (server_end, client_end) = UnixStream::pair().unwrap();
    let server = connection::Builder::unix_stream(server_end)
        .server(zbus::Guid::generate())
        .p2p();
    let client = connection::Builder::unix_stream(client_end).p2p();
    block_on(async { futures_util::try_join!(server.build(), client.build()) }).unwrap()
}

/// The member and flags of the call `call` makes, which must go to `at` (destination, path and
/// interface); `server` answers it with an error.
fn record<T>(
    server: &Connection,
    at: (&str, &str, &str),
    call: impl Future<Output = zbus::Result<T>>,
) -> (String, Flags) {
    let mut calls = MessageStream::from(server);
    let answer = async {
        let message = calls.next().await.unwrap().unwrap();
        let header = message.header();
        server
            .reply_error(&header, "org.freedesktop.DBus.Error.Failed", &"recorded")
            .await
            .unwrap();
        let name = |n: Option<String>| n.unwrap_or_default();
        let went = (
            name(header.destination().map(ToString::to_string)),
            name(header.path().map(ToString::to_string)),
            name(header.interface().map(ToString::to_string)),
        );
        assert_eq!((went.0.as_str(), went.1.as_str(), went.2.as_str()), at);
        (
            name(header.member().map(ToString::to_string)),
            header.primary().flags(),
        )
    };
    let (seen, answered) = block_on(async { futures_util::join!(answer, call) });
    assert!(
        answered.is_err(),
        "the peer answers every call with an error"
    );
    seen
}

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
        ("SetParameter", none),
        ("BlockDevice", none),
        ("ApplyRules", prompt),
        ("ApplyPreset", prompt),
        ("ReadState", none),
        ("Pause", prompt),
        ("EndPaused", none),
        ("LockForScreen", none),
        ("UnlockForScreen", none),
        ("Settle", none),
        ("SetActivePreset", none),
        ("ListPresets", none),
        ("ReadPreset", none),
        ("SavePreset", prompt),
        ("RenamePreset", prompt),
        ("DeletePreset", prompt),
    ];
    let seen: Vec<(&str, Flags)> = seen.iter().map(|(m, f)| (m.as_str(), *f)).collect();
    assert_eq!(seen, wanted);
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
    let seen: Vec<(&str, Flags)> = seen.iter().map(|(m, f)| (m.as_str(), *f)).collect();
    let none = Flags::empty();
    assert_eq!(
        seen,
        [
            ("GetUnit", none),
            ("StopUnit", none),
            ("ResetFailedUnit", none),
            ("StartTransientUnit", none),
        ]
    );
}
