//! The preset store's methods (ADR 0020): authorization first, the prompt's details, the second
//! look after the prompt, and the bus.

use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::path::PathBuf;

use super::*;
use crate::presets::{PresetStore, StoreError, parse_rules};
use crate::protect::presets::read_saved;

const KEYBOARD: &str = "allow id 046d:c31c name \"USB Keyboard\"";
const STICK: &str = "allow id 0781:5581 name \"Stick\"";
const PHONE: &str = "block id 18d1:4ee7 name \"Phone\"";
const SENDER: (&str, bool) = (":1.5", true);

/// A store of its own under the system's temporary directory, owned by whoever runs the test (it
/// stands in for root), removed when dropped.
struct Store(PathBuf);

impl Store {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "usbguard-gui-helper-presets-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn store(&self) -> PresetStore {
        PresetStore::new(self.0.join("state"), fs::metadata(&self.0).unwrap().uid())
    }

    fn put(&self, id: &str, name: &str, rules: &str) {
        self.store()
            .write(id, name, &parse_rules(rules).unwrap())
            .unwrap();
    }

    fn file(&self, id: &str) -> PathBuf {
        self.0.join("state/presets").join(format!("{id}.toml"))
    }

    fn text(&self, id: &str) -> Option<String> {
        fs::read_to_string(self.file(id)).ok()
    }

    fn damage(&self, id: &str) {
        fs::write(self.file(id), "not a preset [").unwrap();
        fs::set_permissions(self.file(id), fs::Permissions::from_mode(0o600)).unwrap();
    }
}

impl Drop for Store {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn key(result: &Result<impl std::fmt::Debug>) -> String {
    match result {
        Err(Error::Refused(message)) => StoreError::key_of(message).to_owned(),
        other => format!("{other:?}"),
    }
}

fn pairs(details: &Details) -> Vec<(&'static str, &str)> {
    details
        .pairs
        .iter()
        .map(|(k, v)| (*k, v.as_str()))
        .collect()
}

fn request(expected: &[&str], target: &[&str]) -> apply::Request {
    apply::Request {
        expected: rules(expected),
        target: rules(target),
        options: Options::default(),
    }
}

#[test]
fn a_caller_polkit_would_never_allow_learns_nothing_from_the_store() {
    let dir = Store::new("never");
    dir.put("home", "Home", KEYBOARD);
    dir.damage("home");
    dir.put("travel", "Travel", STICK);
    let store = dir.store();
    let before = (dir.text("home"), dir.text("travel"));
    let daemon = FakeDaemon::new().with_rule_file(rules(&[KEYBOARD]));
    let reach = Watched::new(daemon.clone());
    let authority = FakeAuthority::refusing();
    let caller = (":1.9", true);
    for id in ["home", "travel", "gone"] {
        assert_eq!(
            block_on(read_preset(&store, &authority, ":1.9", id)),
            Err(Error::NotAuthorized)
        );
        assert_eq!(
            block_on(save_preset(&store, &authority, caller, id, "Home", STICK)),
            Err(Error::NotAuthorized)
        );
        assert_eq!(
            block_on(rename_preset(&store, &authority, caller, id, "Other")),
            Err(Error::NotAuthorized)
        );
        assert_eq!(
            block_on(delete_preset(&store, &authority, caller, id)),
            Err(Error::NotAuthorized)
        );
        let applied = block_on(apply_preset(
            &reach,
            &store,
            &authority,
            caller,
            id,
            &request(&[KEYBOARD], &[STICK]),
        ));
        assert!(
            matches!(
                applied,
                Err(ApplyError::Daemon {
                    cause: Error::NotAuthorized,
                    ..
                })
            ),
            "{applied:?}"
        );
    }
    assert_eq!(
        block_on(list_presets(&store, &authority, ":1.9")),
        Err(Error::NotAuthorized)
    );
    assert_eq!(
        block_on(save_preset(&store, &authority, caller, "", "New", STICK)),
        Err(Error::NotAuthorized)
    );
    assert_eq!((dir.text("home"), dir.text("travel")), before);
    assert_eq!(reach.reached(), 0, "the daemon was not reached");
    assert!(
        authority
            .prompts()
            .iter()
            .all(|(_, interactive)| !interactive),
        "no prompt"
    );
    assert_eq!(daemon.rule_file(), rules(&[KEYBOARD]));
}

#[test]
fn a_store_that_is_not_safe_is_not_told_to_a_caller_polkit_refuses() {
    let dir = Store::new("unsafe-refused");
    let elsewhere = dir.0.join("elsewhere");
    fs::create_dir_all(elsewhere.join("presets")).unwrap();
    symlink(&elsewhere, dir.0.join("state")).unwrap();
    let store = dir.store();
    assert_eq!(
        block_on(list_presets(&store, &FakeAuthority::refusing(), ":1.9")),
        Err(Error::NotAuthorized)
    );
    let listed = block_on(list_presets(&store, &FakeAuthority::new(true), ":1.5"));
    assert_eq!(key(&listed), "unsafeStore");
}

#[test]
fn listing_and_reading_need_no_prompt_and_damaged_files_say_why() {
    let dir = Store::new("list");
    dir.put("home", "Home", &format!("{KEYBOARD}\n# off: {STICK}\n"));
    dir.put("broken", "Broken", STICK);
    dir.damage("broken");
    let store = dir.store();
    let authority = FakeAuthority::new(true);
    let listed = block_on(list_presets(&store, &authority, ":1.5")).unwrap();
    assert_eq!(listed.len(), 2);
    assert_eq!(
        (listed[0].id.as_str(), listed[0].name.as_str()),
        ("broken", "")
    );
    assert!(
        listed[0].problem.starts_with("unreadable: "),
        "{:?}",
        listed[0]
    );
    assert_eq!(
        listed[1],
        Listed {
            id: "home".to_owned(),
            name: "Home".to_owned(),
            rules: 1,
            problem: String::new(),
        }
    );
    let (name, text) = block_on(read_preset(&store, &authority, ":1.5", "home")).unwrap();
    assert_eq!(
        (name.as_str(), text),
        ("Home", format!("{KEYBOARD}\n# off: {STICK}\n"))
    );
    assert_eq!(
        key(&block_on(read_preset(&store, &authority, ":1.5", "broken"))),
        "damaged"
    );
    assert_eq!(
        key(&block_on(read_preset(&store, &authority, ":1.5", "../x"))),
        "invalidId"
    );
    let asked = authority.prompts();
    assert!(
        asked
            .iter()
            .all(|(d, i)| d.action == READ_PRESETS_ACTION && !i),
        "{asked:?}"
    );
    // a session polkit does not let read (an inactive one) is refused
    let denied = FakeAuthority::new(false);
    assert_eq!(
        block_on(list_presets(&store, &denied, ":1.5")),
        Err(Error::NotAuthorized)
    );
}

#[test]
fn a_new_preset_is_saved_behind_one_prompt_with_the_helper_s_own_counts() {
    let dir = Store::new("save-new");
    let store = dir.store();
    let authority = FakeAuthority::new(true);
    let text = format!("{KEYBOARD}\n{STICK}\n{PHONE}\n# off: allow id 1111:1111\n");
    let id = block_on(save_preset(
        &store,
        &authority,
        SENDER,
        "",
        " Home dock ",
        &text,
    ))
    .unwrap();
    assert_eq!(id, "home-dock");
    let prompts = authority.prompts();
    assert_eq!(prompts.len(), 1);
    assert_eq!(prompts[0].0.action, SAVE_NEW_PRESET_ACTION);
    assert!(prompts[0].1, "the prompt may show");
    assert_eq!(
        pairs(&prompts[0].0),
        [
            ("name", "Home dock"),
            ("added", "3"),
            ("allowing", "2"),
            ("removed", "0"),
            ("moved", "0")
        ]
    );
    let stored = dir.text("home-dock").unwrap();
    assert!(stored.contains("version = 2"), "{stored}");
    assert_eq!(
        fs::metadata(dir.file("home-dock")).unwrap().mode() & 0o777,
        0o600
    );
}

#[test]
fn saving_an_existing_preset_counts_against_the_stored_copy_and_keeps_its_id() {
    let dir = Store::new("save-existing");
    dir.put("home", "Home", &format!("{KEYBOARD}\n{PHONE}\n"));
    let store = dir.store();
    let authority = FakeAuthority::new(true);
    let id = block_on(save_preset(
        &store,
        &authority,
        SENDER,
        "home",
        "Home",
        &format!("{KEYBOARD}\n{STICK}\n"),
    ))
    .unwrap();
    assert_eq!(id, "home");
    assert_eq!(
        pairs(&authority.prompts()[0].0),
        [
            ("name", "Home"),
            ("added", "1"),
            ("allowing", "1"),
            ("removed", "1"),
            ("moved", "0")
        ]
    );
    assert!(dir.text("home").unwrap().contains("Stick"));
    // a save that would also rename is refused before any prompt
    let renaming = block_on(save_preset(
        &store, &authority, SENDER, "home", "Office", STICK,
    ));
    assert_eq!(key(&renaming), "nameDiffers");
    assert_eq!(authority.prompts().len(), 1);
}

#[test]
fn a_new_preset_whose_id_is_taken_gets_another() {
    let dir = Store::new("save-collide");
    dir.put("home", "Home", KEYBOARD);
    let store = dir.store();
    let authority = FakeAuthority::new(true);
    let id = block_on(save_preset(&store, &authority, SENDER, "", "Home!", STICK)).unwrap();
    assert_eq!(id, "home-2");
    let taken = block_on(save_preset(&store, &authority, SENDER, "", "HOME", STICK));
    assert_eq!(key(&taken), "nameTaken");
}

#[test]
fn a_save_its_arguments_refuse_asks_nobody() {
    let dir = Store::new("save-refused");
    let store = dir.store();
    let authority = FakeAuthority::new(true);
    let many = "allow\n".repeat(crate::rule::SET_MAX_RULES + 1);
    for (id, name, rules, expected) in [
        ("../etc", "Home", STICK, "invalidId"),
        ("Home", "Home", STICK, "invalidId"),
        ("", " ", STICK, "emptyName"),
        ("", "a\nb", STICK, "invalidName"),
        ("", "Home", "allow id nonsense", "invalidRules"),
        ("", "Home", many.as_str(), "invalidRules"),
    ] {
        let saved = block_on(save_preset(&store, &authority, SENDER, id, name, rules));
        assert_eq!(key(&saved), expected, "{id:?} {name:?}");
    }
    assert!(authority.asked().is_empty(), "polkit was not asked");
    assert!(!dir.0.join("state").exists(), "nothing was made");
}

#[test]
fn a_dismissed_prompt_saves_renames_and_deletes_nothing() {
    let dir = Store::new("dismissed");
    dir.put("home", "Home", KEYBOARD);
    let store = dir.store();
    let before = dir.text("home");
    let authority = FakeAuthority::new(false);
    assert_eq!(
        block_on(save_preset(
            &store, &authority, SENDER, "home", "Home", STICK
        )),
        Err(Error::NotAuthorized)
    );
    assert_eq!(
        block_on(save_preset(&store, &authority, SENDER, "", "New", STICK)),
        Err(Error::NotAuthorized)
    );
    assert_eq!(
        block_on(rename_preset(&store, &authority, SENDER, "home", "Office")),
        Err(Error::NotAuthorized)
    );
    assert_eq!(
        block_on(delete_preset(&store, &authority, SENDER, "home")),
        Err(Error::NotAuthorized)
    );
    assert_eq!(dir.text("home"), before);
    assert_eq!(store.list().unwrap().len(), 1);
}

#[test]
fn a_stored_copy_that_changed_while_the_prompt_was_open_is_not_overwritten() {
    let dir = Store::new("meddled");
    dir.put("home", "Home", KEYBOARD);
    let store = dir.store();
    let meddler = dir.store();
    let authority = FakeAuthority::meddling(move || {
        meddler
            .write("home", "Home", &parse_rules(PHONE).unwrap())
            .unwrap();
    });
    let saved = block_on(save_preset(
        &store, &authority, SENDER, "home", "Home", STICK,
    ));
    assert_eq!(key(&saved), "changed");
    assert!(
        dir.text("home").unwrap().contains("Phone"),
        "the change in between stays"
    );

    let meddler = dir.store();
    let authority = FakeAuthority::meddling(move || {
        meddler
            .write("home", "Home", &parse_rules(KEYBOARD).unwrap())
            .unwrap();
    });
    let renamed = block_on(rename_preset(&store, &authority, SENDER, "home", "Office"));
    assert_eq!(key(&renamed), "changed");
    assert!(dir.text("home").unwrap().contains("name = \"Home\""));

    let meddler = dir.store();
    let authority = FakeAuthority::meddling(move || {
        meddler
            .write("home", "Home", &parse_rules(STICK).unwrap())
            .unwrap();
    });
    let deleted = block_on(delete_preset(&store, &authority, SENDER, "home"));
    assert_eq!(key(&deleted), "changed");
    assert!(dir.text("home").is_some());

    // a new preset whose name another save took while the prompt was open
    let meddler = dir.store();
    let authority = FakeAuthority::meddling(move || {
        meddler
            .write("travel", "Travel", &parse_rules(STICK).unwrap())
            .unwrap();
    });
    let saved = block_on(save_preset(&store, &authority, SENDER, "", "Travel", PHONE));
    assert_eq!(key(&saved), "nameTaken");
    assert!(dir.text("travel").unwrap().contains("Stick"));
}

#[test]
fn a_rename_names_both_names_and_its_own_name_asks_nothing() {
    let dir = Store::new("rename");
    dir.put("home", "Home", KEYBOARD);
    dir.put("travel", "Travel", STICK);
    let store = dir.store();
    let authority = FakeAuthority::new(true);
    block_on(rename_preset(
        &store,
        &authority,
        SENDER,
        "home",
        "Home dock",
    ))
    .unwrap();
    assert_eq!(authority.prompts()[0].0.action, RENAME_PRESET_ACTION);
    assert_eq!(
        pairs(&authority.prompts()[0].0),
        [("was", "Home"), ("name", "Home dock")]
    );
    assert!(dir.text("home").unwrap().contains("Home dock"));
    assert!(
        dir.text("home").unwrap().contains("Keyboard"),
        "its rules stay"
    );
    block_on(rename_preset(
        &store,
        &authority,
        SENDER,
        "home",
        " Home dock ",
    ))
    .unwrap();
    assert_eq!(authority.prompts().len(), 1, "no prompt for its own name");
    let taken = block_on(rename_preset(&store, &authority, SENDER, "home", "travel"));
    assert_eq!(key(&taken), "nameTaken");
    let gone = block_on(rename_preset(&store, &authority, SENDER, "gone", "Gone"));
    assert_eq!(key(&gone), "notFound");
}

#[test]
fn a_damaged_preset_is_deleted_under_its_id_and_never_rewritten() {
    let dir = Store::new("delete");
    dir.put("broken", "Broken", KEYBOARD);
    dir.damage("broken");
    let store = dir.store();
    let authority = FakeAuthority::new(true);
    let saved = block_on(save_preset(
        &store, &authority, SENDER, "broken", "Broken", STICK,
    ));
    assert_eq!(key(&saved), "damaged");
    let renamed = block_on(rename_preset(&store, &authority, SENDER, "broken", "Fixed"));
    assert_eq!(key(&renamed), "damaged");
    block_on(delete_preset(&store, &authority, SENDER, "broken")).unwrap();
    let (details, interactive) = authority.prompts().pop().unwrap();
    assert_eq!(
        (details.action, pairs(&details), interactive),
        (DELETE_PRESET_ACTION, vec![("name", "broken")], true)
    );
    assert_eq!(dir.text("broken"), None);
    let again = block_on(delete_preset(&store, &authority, SENDER, "broken"));
    assert_eq!(key(&again), "notFound");
}

#[test]
fn a_saved_preset_is_applied_behind_one_prompt_that_names_it() {
    let dir = Store::new("apply");
    dir.put("home", "Home dock", &format!("{STICK}\n# off: {PHONE}\n"));
    let store = dir.store();
    let daemon = FakeDaemon::new().with_rule_file(rules(&[KEYBOARD]));
    let authority = FakeAuthority::new(true);
    let outcome = block_on(apply_preset(
        &daemon,
        &store,
        &authority,
        SENDER,
        "home",
        &request(&[KEYBOARD], &[STICK]),
    ))
    .unwrap();
    assert_eq!((outcome.appended, outcome.removed), (1, 1));
    assert_eq!(
        daemon.rule_file(),
        rules(&[STICK]),
        "the disabled rule is never applied"
    );
    let (details, interactive) = authority.prompts().pop().unwrap();
    assert!(interactive);
    assert_eq!(details.action, APPLY_PRESET_ACTION);
    assert_eq!(
        pairs(&details),
        [
            ("name", "Home dock"),
            ("added", "1"),
            ("allowing", "1"),
            ("removed", "1"),
            ("devices", "0")
        ]
    );
}

#[test]
fn a_target_that_is_not_the_stored_preset_is_refused_before_any_prompt() {
    let dir = Store::new("apply-other");
    dir.put("home", "Home", STICK);
    dir.put("broken", "Broken", STICK);
    dir.damage("broken");
    let store = dir.store();
    let daemon = FakeDaemon::new().with_rule_file(rules(&[KEYBOARD]));
    let authority = FakeAuthority::new(true);
    for (id, target) in [
        ("home", PHONE),
        ("broken", STICK),
        ("gone", STICK),
        ("../x", STICK),
    ] {
        let result = block_on(apply_preset(
            &daemon,
            &store,
            &authority,
            SENDER,
            id,
            &request(&[KEYBOARD], &[target]),
        ));
        assert!(
            matches!(
                result,
                Err(ApplyError::Daemon {
                    cause: Error::Refused(_),
                    left: Left::Unchanged,
                    ..
                })
            ),
            "{id}: {result:?}"
        );
    }
    assert!(authority.prompts().is_empty(), "no prompt");
    assert_eq!(daemon.rule_file(), rules(&[KEYBOARD]));
}

#[test]
fn a_preset_changed_in_the_store_while_the_apply_prompt_was_open_is_not_applied() {
    let dir = Store::new("apply-meddled");
    dir.put("home", "Home", STICK);
    let store = dir.store();
    let meddler = dir.store();
    let authority = FakeAuthority::meddling(move || {
        meddler
            .write("home", "Home", &parse_rules(PHONE).unwrap())
            .unwrap();
    });
    let daemon = FakeDaemon::new().with_rule_file(rules(&[KEYBOARD]));
    let result = block_on(apply_preset(
        &daemon,
        &store,
        &authority,
        SENDER,
        "home",
        &request(&[KEYBOARD], &[STICK]),
    ));
    assert!(
        matches!(
            result,
            Err(ApplyError::Daemon {
                cause: Error::Refused(_),
                left: Left::Unchanged,
                ..
            })
        ),
        "{result:?}"
    );
    assert_eq!(daemon.rule_file(), rules(&[KEYBOARD]));
}

/// Serves the helper with `store` on a socket pair; returns the client end.
fn serve_store(daemon: &FakeDaemon, authority: FakeAuthority, store: PresetStore) -> Connection {
    let service = Service::new(daemon.clone(), authority, |_| {}).with_store(store);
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

#[test]
fn the_app_reads_saves_renames_applies_and_deletes_presets_through_the_bus() {
    let dir = Store::new("bus");
    dir.put("broken", "Broken", STICK);
    dir.damage("broken");
    let daemon = FakeDaemon::new().with_rule_file(rules(&[KEYBOARD]));
    let authority = FakeAuthority::new(true);
    let conn = serve_store(&daemon, authority.clone(), dir.store());
    let id = block_on(save_preset_through(
        &conn,
        "",
        "Home",
        &format!("{STICK}\n# off: {PHONE}\n"),
    ))
    .unwrap();
    assert_eq!(id, "home");
    let saved = block_on(read_saved(&conn)).unwrap().unwrap();
    assert_eq!(saved.presets.len(), 1);
    assert_eq!(saved.presets[0].name(), "Home");
    assert_eq!(saved.presets[0].disabled_count(), 1);
    assert_eq!(saved.damaged.len(), 1);
    assert_eq!(saved.damaged[0].id, "broken");
    assert!(saved.damaged[0].saved);
    let outcome = block_on(crate::protect::apply_preset_through(
        &conn,
        "home",
        &rules(&[KEYBOARD]),
        &rules(&[STICK]),
        Options::default(),
    ))
    .unwrap();
    assert_eq!(outcome.prompts, 1);
    assert_eq!(daemon.rule_file(), rules(&[STICK]));
    block_on(rename_preset_through(&conn, "home", "Home dock")).unwrap();
    let taken = block_on(save_preset_through(&conn, "", "home dock", STICK));
    assert_eq!(key(&taken), "nameTaken");
    block_on(delete_preset_through(&conn, "home")).unwrap();
    block_on(delete_preset_through(&conn, "broken")).unwrap();
    let left = block_on(read_saved(&conn)).unwrap().unwrap();
    assert_eq!(left.presets.len(), 0);
    let interactive: Vec<bool> = authority
        .prompts()
        .iter()
        .filter(|(d, _)| d.action != READ_PRESETS_ACTION)
        .map(|(_, i)| *i)
        .collect();
    assert_eq!(interactive, [true; 5], "every change could prompt");
}

#[test]
fn a_helper_without_a_store_refuses_the_store_s_methods() {
    let daemon = FakeDaemon::new();
    let (conn, _) = serve(&daemon, FakeAuthority::new(true));
    let saved = block_on(save_preset_through(&conn, "", "Home", STICK));
    assert!(matches!(saved, Err(Error::Refused(_))), "{saved:?}");
}

/// The prompt shows a name cleaned; a name cleaning would change is refused, and stored names are
/// compared cleaned, so no two presets read alike in a prompt (ADR 0022).
#[test]
fn a_name_that_would_read_as_another_in_the_prompt_is_refused() {
    let dir = Store::new("lookalike");
    let store = dir.store();
    dir.put("home-dock", "Home dock", KEYBOARD);
    let authority = FakeAuthority::new(true);
    for name in [
        "Travel” to the USB policy (0 rules added",
        "“x",
        "Home \"dock\"",
        "Home (dock)",
        "Home\u{fe0f}",
        "Home\u{3164}dock",
        "Home\u{a0}dock",
        "Home \u{200b}dock",
        "Home  dock",
        "\u{202e}Home dock",
        "Home\u{2060}dock",
    ] {
        let saved = block_on(save_preset(&store, &authority, SENDER, "", name, STICK));
        assert_eq!(key(&saved), "invalidName", "{name:?}");
        let renamed = block_on(rename_preset(&store, &authority, SENDER, "home-dock", name));
        assert_eq!(key(&renamed), "invalidName", "{name:?}");
    }
    let taken = block_on(save_preset(
        &store,
        &authority,
        SENDER,
        "",
        "HOME DOCK",
        STICK,
    ));
    assert_eq!(key(&taken), "nameTaken");
    assert!(authority.prompts().is_empty(), "nothing was asked");
}

#[test]
fn a_saved_preset_and_a_new_one_have_their_own_prompts() {
    let dir = Store::new("new-or-not");
    let store = dir.store();
    dir.put("home", "Home", KEYBOARD);
    let authority = FakeAuthority::new(true);
    block_on(save_preset(
        &store,
        &authority,
        SENDER,
        "home",
        "Home",
        &format!("{KEYBOARD}\n{STICK}\n"),
    ))
    .unwrap();
    block_on(save_preset(&store, &authority, SENDER, "", "Work", STICK)).unwrap();
    let actions: Vec<&str> = authority.prompts().iter().map(|(d, _)| d.action).collect();
    assert_eq!(actions, [SAVE_PRESET_ACTION, SAVE_NEW_PRESET_ACTION]);
}

/// The first match wins, so a save that only reorders changes what the preset does: the prompt
/// counts the rules that moved (ADR 0022).
#[test]
fn a_save_that_only_reorders_counts_the_moved_rules() {
    let dir = Store::new("reorder");
    let store = dir.store();
    dir.put("home", "Home", &format!("{KEYBOARD}\n{STICK}\n{PHONE}\n"));
    let authority = FakeAuthority::new(true);
    block_on(save_preset(
        &store,
        &authority,
        SENDER,
        "home",
        "Home",
        &format!("{PHONE}\n{KEYBOARD}\n{STICK}\n"),
    ))
    .unwrap();
    assert_eq!(
        pairs(&authority.prompts()[0].0),
        [
            ("name", "Home"),
            ("added", "0"),
            ("allowing", "0"),
            ("removed", "0"),
            ("moved", "1")
        ]
    );
}

#[test]
fn a_preset_deleted_between_the_listing_and_its_read_is_left_out() {
    use crate::protect::presets::take_read;
    let mut saved = crate::presets::Saved::default();
    let gone = Err(Error::from(StoreError::NotFound));
    take_read(&mut saved, "gone".to_owned(), gone).unwrap();
    let broken = Err(Error::Refused(
        "damaged: it is not a preset file".to_owned(),
    ));
    take_read(&mut saved, "broken".to_owned(), broken).unwrap();
    take_read(
        &mut saved,
        "home".to_owned(),
        Ok(("Home".to_owned(), STICK.to_owned())),
    )
    .unwrap();
    assert_eq!(saved.presets.len(), 1);
    assert_eq!(saved.damaged.len(), 1);
    assert_eq!(saved.damaged[0].id, "broken");
    assert!(take_read(&mut saved, "x".to_owned(), Err(Error::NotRunning)).is_err());
}
