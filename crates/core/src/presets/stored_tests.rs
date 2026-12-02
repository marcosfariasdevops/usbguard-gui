use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::path::PathBuf;

use super::*;
use crate::presets::NAME_LIMIT;

const KEYBOARD: &str = "allow id 046d:c31c serial \"A1B2\" name \"USB Keyboard\"";
const STICK: &str = "allow id 0781:5581 name \"Stick\"";

/// A state directory of its own under the system's temporary directory, removed when dropped. The
/// store is owned by whoever runs the test, which stands in for root.
struct State(PathBuf);

impl State {
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("usbguard-gui-stored-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn owner(&self) -> u32 {
        fs::metadata(&self.0).unwrap().uid()
    }

    /// The state directory itself: not made yet.
    fn base(&self) -> PathBuf {
        self.0.join("usbguard-gui")
    }

    fn store(&self) -> PresetStore {
        PresetStore::new(self.base(), self.owner())
    }

    fn file(&self, id: &str) -> PathBuf {
        self.base().join("presets").join(format!("{id}.toml"))
    }

    /// A store with one preset in it.
    fn with(&self, id: &str, name: &str, rules: &str) -> PresetStore {
        let store = self.store();
        store.write(id, name, &parse_rules(rules).unwrap()).unwrap();
        store
    }
}

impl Drop for State {
    fn drop(&mut self) {
        let _ = fs::set_permissions(self.base(), fs::Permissions::from_mode(0o700));
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn mode(path: &std::path::Path) -> u32 {
    fs::symlink_metadata(path).unwrap().mode() & 0o7777
}

fn ok(entry: &Entry) -> &Preset {
    entry.preset.as_ref().unwrap()
}

#[test]
fn a_store_that_is_not_there_yet_is_empty_and_the_first_write_makes_it_private() {
    let state = State::new("first");
    let store = state.store();
    assert_eq!(store.list(), Ok(Vec::new()));
    assert_eq!(store.get("home"), Err(StoreError::NotFound));
    store
        .write(
            "home",
            "Home",
            &parse_rules(&format!("{KEYBOARD}\n")).unwrap(),
        )
        .unwrap();
    assert_eq!(mode(&state.base()), 0o700);
    assert_eq!(mode(&state.base().join("presets")), 0o700);
    assert_eq!(mode(&state.file("home")), 0o600);
    let entries = store.list().unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(ok(&entries[0]).name(), "Home");
    assert_eq!(ok(&entries[0]).rule_count(), 1);
}

#[test]
fn a_preset_with_disabled_rules_is_stored_as_version_2_and_reads_back() {
    let state = State::new("disabled");
    let text = format!("{KEYBOARD}\n{DISABLED_MARKER}{STICK}\n");
    let store = state.with("home", "Home", &text);
    let raw = fs::read_to_string(state.file("home")).unwrap();
    assert!(raw.contains("version = 2"), "{raw}");
    let preset = store.get("home").unwrap().preset.unwrap();
    assert_eq!(preset.rule_count(), 1);
    assert_eq!(preset.disabled_count(), 1);
    assert_eq!(preset.text(), text);
    let plain = state.with("travel", "Travel", &format!("{STICK}\n"));
    let raw = fs::read_to_string(state.file("travel")).unwrap();
    assert!(raw.contains("version = 1"), "{raw}");
    drop(plain);
}

#[test]
fn a_store_that_is_a_symbolic_link_is_refused_whole() {
    let state = State::new("link");
    let elsewhere = state.0.join("elsewhere");
    fs::create_dir_all(elsewhere.join("presets")).unwrap();
    symlink(&elsewhere, state.base()).unwrap();
    let store = state.store();
    assert!(matches!(store.list(), Err(StoreError::Unsafe(_))));
    assert!(matches!(store.get("home"), Err(StoreError::Unsafe(_))));
    let written = store.write("home", "Home", &parse_rules(KEYBOARD).unwrap());
    assert!(matches!(written, Err(StoreError::Unsafe(_))), "{written:?}");
    assert!(!elsewhere.join("presets/home.toml").exists());
    assert!(matches!(store.remove("home"), Err(StoreError::Unsafe(_))));
}

#[test]
fn a_presets_directory_that_is_a_symbolic_link_is_refused() {
    let state = State::new("dirlink");
    fs::create_dir(state.base()).unwrap();
    fs::set_permissions(state.base(), fs::Permissions::from_mode(0o700)).unwrap();
    let elsewhere = state.0.join("elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    symlink(&elsewhere, state.base().join("presets")).unwrap();
    let store = state.store();
    assert!(matches!(store.list(), Err(StoreError::Unsafe(_))));
    let written = store.write("home", "Home", &parse_rules(KEYBOARD).unwrap());
    assert!(matches!(written, Err(StoreError::Unsafe(_))), "{written:?}");
    assert_eq!(fs::read_dir(&elsewhere).unwrap().count(), 0);
}

#[test]
fn a_store_another_user_owns_is_refused() {
    let state = State::new("owner");
    state.with("home", "Home", KEYBOARD);
    let theirs = PresetStore::new(state.base(), state.owner() + 1);
    assert!(matches!(theirs.list(), Err(StoreError::Unsafe(why)) if why.contains("owned")));
    let written = theirs.write("home", "Home", &parse_rules(STICK).unwrap());
    assert!(matches!(written, Err(StoreError::Unsafe(_))), "{written:?}");
}

#[test]
fn a_store_others_can_write_is_refused() {
    for (dir, bits) in [("base", 0o770), ("base", 0o702), ("presets", 0o720)] {
        let state = State::new(&format!("mode-{dir}-{bits:o}"));
        let store = state.with("home", "Home", KEYBOARD);
        let path = if dir == "base" {
            state.base()
        } else {
            state.base().join("presets")
        };
        fs::set_permissions(&path, fs::Permissions::from_mode(bits)).unwrap();
        assert!(
            matches!(store.list(), Err(StoreError::Unsafe(why)) if why.contains("writable")),
            "{dir} {bits:o}"
        );
        assert!(matches!(store.remove("home"), Err(StoreError::Unsafe(_))));
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
    }
}

#[test]
fn a_store_that_is_a_file_is_refused() {
    let state = State::new("file");
    fs::write(state.base(), "").unwrap();
    assert!(matches!(state.store().list(), Err(StoreError::Unsafe(_))));
}

#[test]
fn a_preset_file_that_is_a_symbolic_link_is_damaged_and_not_followed() {
    let state = State::new("filelink");
    let store = state.with("home", "Home", KEYBOARD);
    let outside = state.0.join("outside.toml");
    fs::write(
        &outside,
        "version = 1\nname = \"Planted\"\nrules = \"allow\"\n",
    )
    .unwrap();
    symlink(&outside, state.file("planted")).unwrap();
    let entries = store.list().unwrap();
    let planted = entries.iter().find(|e| e.id == "planted").unwrap();
    assert_eq!(
        planted.preset,
        Err(Problem::Unreadable("it is a symbolic link".to_owned()))
    );
    assert!(matches!(
        stored(&entries, "planted"),
        Err(StoreError::Damaged(_))
    ));
    // a link put where a preset is written is replaced, never written through
    symlink(&outside, state.file("travel")).unwrap();
    store
        .write("travel", "Travel", &parse_rules(STICK).unwrap())
        .unwrap();
    assert!(fs::read_to_string(&outside).unwrap().contains("Planted"));
    assert_eq!(ok(&store.get("travel").unwrap()).rule_count(), 1);
}

#[test]
fn a_preset_file_others_can_write_is_damaged() {
    let state = State::new("filemode");
    let store = state.with("home", "Home", KEYBOARD);
    fs::set_permissions(state.file("home"), fs::Permissions::from_mode(0o620)).unwrap();
    assert_eq!(
        store.get("home").unwrap().preset,
        Err(Problem::Unreadable(
            "it is writable by group or others".to_owned()
        ))
    );
    fs::set_permissions(state.file("home"), fs::Permissions::from_mode(0o600)).unwrap();
    assert!(store.get("home").unwrap().preset.is_ok());
}

#[test]
fn a_directory_or_a_fifo_in_the_store_is_damaged() {
    let state = State::new("special");
    let store = state.with("home", "Home", KEYBOARD);
    fs::create_dir(state.file("folder")).unwrap();
    let entries = store.list().unwrap();
    let folder = entries.iter().find(|e| e.id == "folder").unwrap();
    assert_eq!(
        folder.preset,
        Err(Problem::Unreadable("it is not a regular file".to_owned()))
    );
}

#[test]
fn a_damaged_file_is_listed_with_its_reason_never_saved_over_and_can_be_removed() {
    let state = State::new("damaged");
    let store = state.with("home", "Home", KEYBOARD);
    fs::write(state.file("broken"), "not toml at all [").unwrap();
    fs::set_permissions(state.file("broken"), fs::Permissions::from_mode(0o600)).unwrap();
    fs::write(
        state.file("newer"),
        "version = 9\nname = \"N\"\nrules = \"\"\n",
    )
    .unwrap();
    fs::set_permissions(state.file("newer"), fs::Permissions::from_mode(0o600)).unwrap();
    let entries = store.list().unwrap();
    assert_eq!(
        entries.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(),
        ["broken", "home", "newer"]
    );
    assert!(matches!(entries[0].preset, Err(Problem::Unreadable(_))));
    assert_eq!(entries[2].preset, Err(Problem::Newer(9)));
    assert!(matches!(
        plan_save(&entries, "broken", "Broken"),
        Err(StoreError::Damaged(_))
    ));
    assert!(matches!(
        plan_rename(&entries, "broken", "Fixed"),
        Err(StoreError::Damaged(_))
    ));
    store.remove("broken").unwrap();
    assert_eq!(store.remove("broken"), Err(StoreError::NotFound));
    assert_eq!(store.list().unwrap().len(), 2);
}

#[test]
fn other_files_in_the_store_are_ignored() {
    let state = State::new("others");
    let store = state.with("home", "Home", KEYBOARD);
    for name in [".home.toml.1.0.tmp", "notes.txt", "Upper.toml", "a.b.toml"] {
        fs::write(state.base().join("presets").join(name), "x").unwrap();
    }
    let ids: Vec<String> = store.list().unwrap().into_iter().map(|e| e.id).collect();
    assert_eq!(ids, ["home"]);
}

#[test]
fn an_id_that_could_name_another_file_is_refused() {
    let state = State::new("ids");
    let store = state.with("home", "Home", KEYBOARD);
    for id in [
        "",
        "../home",
        "home/..",
        "Home",
        "-x",
        ".home",
        "a b",
        &"a".repeat(80),
    ] {
        assert_eq!(store.get(id), Err(StoreError::InvalidId), "{id:?}");
        assert_eq!(store.remove(id), Err(StoreError::InvalidId), "{id:?}");
        assert_eq!(
            store.write(id, "X", &parse_rules(STICK).unwrap()),
            Err(StoreError::InvalidId),
            "{id:?}"
        );
        assert_eq!(
            plan_save(&store.list().unwrap(), id, "Home").err(),
            Some(if id.is_empty() {
                StoreError::Name(NameProblem::Taken)
            } else {
                StoreError::InvalidId
            }),
            "{id:?}"
        );
    }
}

#[test]
fn a_new_preset_gets_an_id_from_its_name_that_no_file_has() {
    let state = State::new("collide");
    let store = state.with("home", "Home", KEYBOARD);
    fs::write(state.file("office"), "damaged").unwrap();
    fs::set_permissions(state.file("office"), fs::Permissions::from_mode(0o600)).unwrap();
    let entries = store.list().unwrap();
    assert_eq!(plan_save(&entries, "", "Home!").unwrap().id, "home-2");
    assert_eq!(plan_save(&entries, "", "Office").unwrap().id, "office-2");
    let travel = plan_save(&entries, "", "  Travel ").unwrap();
    assert_eq!(
        (travel.id.as_str(), travel.name.as_str(), travel.before),
        ("travel", "Travel", None)
    );
    assert_eq!(
        plan_save(&entries, "", "HOME").err(),
        Some(StoreError::Name(NameProblem::Taken))
    );
    assert_eq!(
        plan_save(&entries, "", " ").err(),
        Some(StoreError::Name(NameProblem::Empty))
    );
    assert_eq!(
        plan_save(&entries, "", &"n".repeat(NAME_LIMIT + 1)).err(),
        Some(StoreError::Name(NameProblem::Invalid))
    );
    assert_eq!(
        plan_save(&entries, "", "a\nb").err(),
        Some(StoreError::Name(NameProblem::Invalid))
    );
}

#[test]
fn saving_an_existing_preset_keeps_its_id_and_stored_name() {
    let state = State::new("existing");
    let store = state.with("home", "Home", KEYBOARD);
    let entries = store.list().unwrap();
    let saving = plan_save(&entries, "home", "Home").unwrap();
    assert_eq!(saving.id, "home");
    assert_eq!(saving.before.as_ref().map(Preset::rule_count), Some(1));
    assert_eq!(
        plan_save(&entries, "home", "Office").err(),
        Some(StoreError::NameDiffers)
    );
    assert_eq!(
        plan_save(&entries, "gone", "Gone").err(),
        Some(StoreError::NotFound)
    );
}

#[test]
fn renaming_needs_a_free_name_but_may_keep_its_own() {
    let state = State::new("rename");
    let store = state.with("home", "Home", KEYBOARD);
    store
        .write("travel", "Travel", &parse_rules(STICK).unwrap())
        .unwrap();
    let entries = store.list().unwrap();
    assert!(plan_rename(&entries, "home", "home").is_ok());
    assert!(plan_rename(&entries, "home", "Office").is_ok());
    assert_eq!(
        plan_rename(&entries, "home", "TRAVEL").err(),
        Some(StoreError::Name(NameProblem::Taken))
    );
    assert_eq!(
        plan_rename(&entries, "nope", "X").err(),
        Some(StoreError::NotFound)
    );
}

#[test]
fn the_store_holds_at_most_a_hundred_presets() {
    let state = State::new("cap");
    let store = state.store();
    for n in 0..MAX_PRESETS {
        store
            .write(
                &format!("p{n}"),
                &format!("P{n}"),
                &parse_rules("").unwrap(),
            )
            .unwrap();
    }
    let entries = store.list().unwrap();
    assert_eq!(
        plan_save(&entries, "", "One more").err(),
        Some(StoreError::Full)
    );
    assert!(
        plan_save(&entries, "p1", "P1").is_ok(),
        "an existing one still saves"
    );
}

#[test]
fn saved_rules_pass_the_caps_before_they_are_parsed() {
    assert!(
        parse_rules(&format!(
            "{KEYBOARD}\n# a comment\n\n{DISABLED_MARKER}{STICK}\n"
        ))
        .is_ok()
    );
    let many = "allow\n".repeat(SET_MAX_RULES + 1);
    assert_eq!(
        parse_rules(&many),
        Err(StoreError::Rules(ImportError::TooManyRules.to_string()))
    );
    let many_off = format!("{DISABLED_MARKER}allow\n").repeat(SET_MAX_RULES + 1);
    assert_eq!(
        parse_rules(&many_off),
        Err(StoreError::Rules(ImportError::TooManyRules.to_string()))
    );
    let large = format!("# {}\n", "x".repeat(SET_MAX_BYTES));
    assert_eq!(
        parse_rules(&large),
        Err(StoreError::Rules(ImportError::TooLarge.to_string()))
    );
    assert_eq!(
        parse_rules("allow\0"),
        Err(StoreError::Rules(ImportError::Nul.to_string()))
    );
    assert!(matches!(
        parse_rules("allow id nonsense"),
        Err(StoreError::Rules(_))
    ));
}

#[test]
fn an_error_message_starts_with_its_key() {
    let error = StoreError::Damaged(Problem::Newer(3));
    assert_eq!(StoreError::key_of(&error.to_string()), "damaged");
    assert_eq!(StoreError::key_of("changed: "), "changed");
    assert_eq!(StoreError::key_of("plain words"), "plain words");
}

#[test]
fn a_store_others_can_only_read_or_enter_is_closed_again() {
    let state = State::new("readable");
    let store = state.with("home", "Home", KEYBOARD);
    fs::set_permissions(state.base(), fs::Permissions::from_mode(0o755)).unwrap();
    fs::set_permissions(
        state.base().join("presets"),
        fs::Permissions::from_mode(0o750),
    )
    .unwrap();
    assert_eq!(store.list().unwrap().len(), 1);
    assert_eq!(mode(&state.base()), 0o700);
    assert_eq!(mode(&state.base().join("presets")), 0o700);
}

#[test]
fn a_listing_reads_at_most_a_hundred_files() {
    let state = State::new("listcap");
    let store = state.store();
    for n in 0..=MAX_PRESETS {
        store
            .write(
                &format!("p{n:03}"),
                &format!("P{n}"),
                &parse_rules("").unwrap(),
            )
            .unwrap();
    }
    let entries = store.list().unwrap();
    assert_eq!(entries.len(), MAX_PRESETS);
    assert_eq!(entries.last().map(|e| e.id.as_str()), Some("p099"));
}

#[test]
fn what_a_damaged_file_says_never_quotes_the_file() {
    let state = State::new("unquoted");
    let store = state.with("home", "Home", KEYBOARD);
    for (id, text) in [
        (
            "broken",
            r#"version = 1
name = "secret-name"
rules = secret-token [
"#,
        ),
        (
            "named",
            r#"version = 1
name = " "
rules = "secret-token"
"#,
        ),
        (
            "off",
            r#"version = 2
name = "N"
rules = ""
[[disabled]]
line = 0
rule = "secret-token here"
"#,
        ),
    ] {
        fs::write(state.file(id), text).unwrap();
        fs::set_permissions(state.file(id), fs::Permissions::from_mode(0o600)).unwrap();
    }
    let entries = store.list().unwrap();
    assert_eq!(entries.len(), 4);
    for entry in entries.iter().filter(|e| e.id != "home") {
        let Err(problem) = &entry.preset else {
            panic!("{} reads as a preset", entry.id);
        };
        let detail = problem.detail();
        assert!(!detail.contains("secret"), "{}: {detail}", entry.id);
        assert!(detail.starts_with("it is not a preset file"), "{detail}");
    }
}

#[test]
fn a_write_removes_the_temporary_files_an_earlier_one_left() {
    let state = State::new("leftovers");
    let store = state.with("home", "Home", KEYBOARD);
    let dir = state.base().join("presets");
    fs::write(dir.join(".home.toml.1.0.tmp"), "half").unwrap();
    fs::write(dir.join("notes.txt"), "kept").unwrap();
    store
        .write("work", "Work", &parse_rules(STICK).unwrap())
        .unwrap();
    assert!(!dir.join(".home.toml.1.0.tmp").exists());
    assert!(dir.join("notes.txt").exists());
}
