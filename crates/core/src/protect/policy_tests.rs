//! The packaged polkit policy against the helper's code (ADR 0007, 0015, 0020): the same action ids,
//! the exact defaults, and every method of the bus interface asking polkit about its own action.

use std::collections::BTreeSet;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;

use super::*;

const POLICY: &str =
    include_str!("../../../../packaging/helper/dev.marcosfarias.UsbguardGui.policy");

/// Each action and its `(allow_any, allow_inactive, allow_active)`, as the policy file sets them
/// today. A looser default is a decision for an ADR, not for a quiet edit.
const DEFAULTS: [(&str, (&str, &str, &str)); 11] = [
    (ACTION, ("no", "no", "yes")),
    (READ_PRESETS_ACTION, ("no", "no", "yes")),
    (READ_STATE_ACTION, ("no", "no", "yes")),
    (PAUSE_ACTION, ("no", "no", "auth_admin")),
    (keep::LOGOUT_PAUSE_ACTION, ("no", "no", "auth_admin")),
    (APPLY_ACTION, ("no", "no", "auth_admin")),
    (SAVE_NEW_PRESET_ACTION, ("no", "no", "auth_admin")),
    (SAVE_PRESET_ACTION, ("no", "no", "auth_admin")),
    (RENAME_PRESET_ACTION, ("no", "no", "auth_admin")),
    (DELETE_PRESET_ACTION, ("no", "no", "auth_admin")),
    (APPLY_PRESET_ACTION, ("no", "no", "auth_admin")),
];

/// The text between `<tag>` and `</tag>` in `text`.
fn between<'a>(text: &'a str, tag: &str) -> &'a str {
    let open = format!("<{tag}>");
    let start = text.find(&open).unwrap_or_else(|| panic!("no <{tag}>")) + open.len();
    let end = start + text[start..].find(&format!("</{tag}>")).unwrap();
    &text[start..end]
}

/// The policy's actions: id and the text of the action element.
fn actions() -> Vec<(&'static str, &'static str)> {
    POLICY
        .split("<action id=\"")
        .skip(1)
        .map(|part| {
            let (id, rest) = part.split_once('"').unwrap();
            (id, rest.split_once("</action>").unwrap().0)
        })
        .collect()
}

#[test]
fn the_policy_holds_exactly_the_actions_the_code_checks_with_exactly_their_defaults() {
    let in_policy: BTreeSet<_> = actions().iter().map(|(id, _)| *id).collect();
    assert_eq!(in_policy.len(), actions().len(), "an action id twice");
    let in_code: BTreeSet<_> = DEFAULTS.iter().map(|(id, _)| *id).collect();
    assert_eq!(in_policy, in_code);
    for (id, text) in actions() {
        let defaults = between(text, "defaults");
        let found = (
            between(defaults, "allow_any"),
            between(defaults, "allow_inactive"),
            between(defaults, "allow_active"),
        );
        let expected = DEFAULTS.iter().find(|(known, _)| *known == id).unwrap().1;
        assert_eq!(found, expected, "{id}");
    }
}

/// Records the action of every polkit question and answers no, so the call ends there.
#[derive(Clone, Default)]
struct Recorder(Arc<Mutex<Vec<&'static str>>>);

impl Authority for Recorder {
    fn allows(&self, _sender: &str) -> impl Future<Output = Result<bool>> {
        self.0.lock().unwrap().push(ACTION);
        std::future::ready(Ok(false))
    }

    fn may(&self, _sender: &str, action: &'static str) -> impl Future<Output = Result<bool>> {
        self.0.lock().unwrap().push(action);
        std::future::ready(Ok(false))
    }

    fn authorizes(
        &self,
        _sender: &str,
        details: &Details,
        _interactive: bool,
    ) -> impl Future<Output = Result<bool>> {
        self.0.lock().unwrap().push(details.action);
        std::future::ready(Ok(false))
    }
}

/// The helper's interface on a socket pair, with a preset store that is never reached (polkit
/// says no first), and the client end.
fn serve_recording(recorder: &Recorder) -> Connection {
    let store = PresetStore::new(PathBuf::from("/nonexistent/usbguard-gui-helper-test"), 0);
    let keeping = Keeping::new(
        PathBuf::from("/nonexistent/usbguard-gui-helper-test/run"),
        PathBuf::from("/nonexistent/usbguard-gui-helper-test"),
        0,
    );
    let service = Service::new(FakeDaemon::new(), recorder.clone(), |_| {})
        .with_store(store)
        .with_keeping(keeping);
    let (server_end, client_end) = UnixStream::pair().unwrap();
    let server = connection::Builder::unix_stream(server_end)
        .server(zbus::Guid::generate())
        .p2p()
        .serve_at(OBJECT_PATH, service);
    let client = connection::Builder::unix_stream(client_end).p2p();
    let (server, client) =
        block_on(async { futures_util::try_join!(server.build(), client.build()) }).unwrap();
    // The server connection serves for as long as it lives.
    std::mem::forget(server);
    client
}

/// The methods of the helper's interface, as it introspects.
fn methods_on_the_bus(conn: &Connection) -> BTreeSet<String> {
    let reply = block_on(conn.call_method(
        None::<&str>,
        OBJECT_PATH,
        Some("org.freedesktop.DBus.Introspectable"),
        "Introspect",
        &(),
    ))
    .unwrap();
    let xml: String = reply.body().deserialize().unwrap();
    let start = xml
        .find(&format!("<interface name=\"{INTERFACE}\">"))
        .unwrap();
    let ours = &xml[start..start + xml[start..].find("</interface>").unwrap()];
    ours.split("<method name=\"")
        .skip(1)
        .map(|part| part.split_once('"').unwrap().0.to_owned())
        .collect()
}

/// Calls `method` with `body` on a fresh service and returns the actions polkit was asked about.
fn asked_by<B>(method: &str, body: &B) -> Vec<&'static str>
where
    B: serde::Serialize + zbus::zvariant::DynamicType,
{
    let recorder = Recorder::default();
    let conn = serve_recording(&recorder);
    let reply =
        block_on(conn.call_method(None::<&str>, OBJECT_PATH, Some(INTERFACE), method, body));
    assert!(
        reply.is_err(),
        "{method} went through with polkit saying no"
    );
    recorder.0.lock().unwrap().clone()
}

#[test]
fn every_method_asks_polkit_about_its_own_action() {
    let no_rules: Vec<String> = Vec::new();
    let apply = ("", no_rules.clone(), no_rules.clone(), 0_u32, false);
    let calls: Vec<(&str, Vec<&'static str>)> = vec![
        (
            "SetParameter",
            asked_by("SetParameter", &("ImplicitPolicyTarget", "block")),
        ),
        ("BlockDevice", asked_by("BlockDevice", &(1_u32,))),
        ("ApplyRules", asked_by("ApplyRules", &apply)),
        ("ListPresets", asked_by("ListPresets", &())),
        ("ReadPreset", asked_by("ReadPreset", &("a",))),
        ("SavePreset", asked_by("SavePreset", &("", "Work", ""))),
        ("RenamePreset", asked_by("RenamePreset", &("a", "B"))),
        ("DeletePreset", asked_by("DeletePreset", &("a",))),
        (
            "ApplyPreset",
            asked_by(
                "ApplyPreset",
                &("a", no_rules.clone(), no_rules, 0_u32, false),
            ),
        ),
        ("ReadState", asked_by("ReadState", &())),
        ("Pause", asked_by("Pause", &(15_u32,))),
        ("CheckPaused", asked_by("CheckPaused", &(true,))),
        ("EndPaused", asked_by("EndPaused", &())),
        ("LockForScreen", asked_by("LockForScreen", &())),
        ("UnlockForScreen", asked_by("UnlockForScreen", &())),
        ("Settle", asked_by("Settle", &())),
        ("SetActivePreset", asked_by("SetActivePreset", &("a",))),
    ];
    let expected: [(&str, &str); 17] = [
        ("SetParameter", ACTION),
        ("BlockDevice", ACTION),
        ("ApplyRules", APPLY_ACTION),
        ("ListPresets", READ_PRESETS_ACTION),
        ("ReadPreset", READ_PRESETS_ACTION),
        ("SavePreset", SAVE_NEW_PRESET_ACTION),
        ("RenamePreset", RENAME_PRESET_ACTION),
        ("DeletePreset", DELETE_PRESET_ACTION),
        ("ApplyPreset", APPLY_PRESET_ACTION),
        ("ReadState", READ_STATE_ACTION),
        ("Pause", PAUSE_ACTION),
        ("CheckPaused", ACTION),
        ("EndPaused", ACTION),
        ("LockForScreen", ACTION),
        ("UnlockForScreen", ACTION),
        ("Settle", ACTION),
        ("SetActivePreset", ACTION),
    ];
    for ((method, asked), (named, action)) in calls.iter().zip(expected) {
        assert_eq!(*method, named);
        assert_eq!(asked.first(), Some(&action), "{method}: {asked:?}");
    }
    // A method added to the interface has to be added here, with its action.
    let conn = serve_recording(&Recorder::default());
    let on_bus = methods_on_the_bus(&conn);
    let tested: BTreeSet<String> = expected.iter().map(|(m, _)| (*m).to_owned()).collect();
    assert_eq!(on_bus, tested);
}

#[test]
fn saving_over_a_saved_preset_asks_about_save_preset() {
    let asked = asked_by("SavePreset", &("existing", "Work", ""));
    assert_eq!(asked.first(), Some(&SAVE_PRESET_ACTION), "{asked:?}");
}

#[test]
fn pausing_until_logout_asks_for_its_own_admin_authorization() {
    assert_eq!(asked_by("Pause", &(0_u32,)), [keep::LOGOUT_PAUSE_ACTION]);
}
