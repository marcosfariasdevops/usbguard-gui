use std::path::PathBuf;

use futures_executor::block_on;

use super::*;
use crate::daemon::{DeviceHandle, FakeDaemon, PluggedDevice};
use crate::rule::parse_rule;

/// A directory of its own under the system's temporary directory, removed when dropped.
struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "usbguard-gui-presets-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    /// The presets directory: not created yet.
    fn presets(&self) -> PathBuf {
        self.0.join("presets")
    }

    fn open(&self) -> Presets {
        Presets::open(Some(self.presets()))
    }

    fn file(&self, id: &str) -> PathBuf {
        self.presets().join(format!("{id}.toml"))
    }

    fn put(&self, id: &str, bytes: &[u8]) {
        fs::create_dir_all(self.presets()).unwrap();
        fs::write(self.file(id), bytes).unwrap();
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const KEYBOARD: &str = "allow id 046d:c31c serial \"A1B2\" name \"USB Keyboard\" hash \"H1\" with-interface { 03:01:01 03:00:00 }";
const STICK: &str = "allow id 0781:5581 name \"Stick\" hash \"S1\" via-port \"1-3\"";

fn device(handle: u32, target: DeviceTarget, text: &str) -> Device {
    let mut rule = parse_rule(text).unwrap();
    rule.set_target(match target {
        DeviceTarget::Allow => Target::Allow,
        DeviceTarget::Block => Target::Block,
        DeviceTarget::Reject => Target::Reject,
    });
    Device {
        handle: DeviceHandle(handle),
        target,
        rule,
    }
}

#[test]
fn a_missing_directory_is_an_empty_list() {
    let dir = Dir::new("missing");
    let presets = dir.open();
    assert_eq!(presets.presets(), []);
    assert_eq!(presets.damaged(), []);
    assert_eq!(presets.problem(), None);
}

#[test]
fn a_preset_survives_a_restart() {
    let dir = Dir::new("restart");
    let id = dir
        .open()
        .create("Home dock", &format!("{KEYBOARD}\n{STICK}\n"))
        .unwrap();
    let again = dir.open();
    let preset = again.get(&id).unwrap();
    assert_eq!(preset.name(), "Home dock");
    assert_eq!(preset.rule_count(), 2);
    assert_eq!(preset.unparsed_count(), 0);
    let text = fs::read_to_string(dir.file(&id)).unwrap();
    assert!(text.contains("version = 1"), "{text}");
    assert!(text.contains("name = \"Home dock\""), "{text}");
}

#[test]
fn comments_blanks_and_unknown_clauses_are_stored_as_written() {
    let dir = Dir::new("unknown");
    let rules = format!("# travel\n\n{KEYBOARD}\nallow id 1234:5678 future-clause \"x\"\nblock\n");
    let id = dir.open().create("Travel", &rules).unwrap();
    let again = dir.open();
    let preset = again.get(&id).unwrap();
    assert_eq!(preset.rule_count(), 2);
    assert_eq!(preset.unparsed_count(), 1);
    assert_eq!(preset.text(), rules);
}

#[test]
fn rules_are_stored_in_canonical_form() {
    let dir = Dir::new("canonical");
    let id = dir
        .open()
        .create("Sloppy", "allow   1234:ABCD   name \"a\"\n")
        .unwrap();
    assert_eq!(
        dir.open().get(&id).unwrap().text(),
        "allow id 1234:abcd name \"a\"\n"
    );
}

#[test]
fn quotes_backslashes_and_other_scripts_in_a_name_and_in_rules_round_trip() {
    let dir = Dir::new("text");
    let rules = "allow id 1234:5678 name \"say \\\"hi\\\" \\\\ \\xc3\\xa9\"\n";
    let id = dir.open().create("Büro \"2\" \\ ☕", rules).unwrap();
    let again = dir.open();
    let preset = again.get(&id).unwrap();
    assert_eq!(preset.name(), "Büro \"2\" \\ ☕");
    assert_eq!(preset.text(), rules);
}

#[test]
fn an_empty_preset_has_no_rules() {
    let dir = Dir::new("empty");
    let id = dir.open().create("Nothing", "").unwrap();
    let again = dir.open();
    assert_eq!(again.get(&id).unwrap().rule_count(), 0);
    assert_eq!(again.get(&id).unwrap().text(), "");
}

#[test]
fn rename_keeps_the_id_the_file_and_the_rules() {
    let dir = Dir::new("rename");
    let mut presets = dir.open();
    let id = presets.create("Home", KEYBOARD).unwrap();
    presets.rename(&id, "Home dock").unwrap();
    assert_eq!(presets.get(&id).unwrap().name(), "Home dock");
    let again = dir.open();
    assert_eq!(again.presets().len(), 1);
    assert_eq!(again.get(&id).unwrap().name(), "Home dock");
    assert_eq!(again.get(&id).unwrap().rule_count(), 1);
    assert!(dir.file(&id).exists());
}

#[test]
fn a_preset_can_change_only_the_case_of_its_own_name() {
    let dir = Dir::new("case");
    let mut presets = dir.open();
    let id = presets.create("home", "").unwrap();
    presets.rename(&id, "Home").unwrap();
    assert_eq!(dir.open().get(&id).unwrap().name(), "Home");
}

#[test]
fn duplicate_copies_the_rules_under_a_new_id_and_leaves_the_original() {
    let dir = Dir::new("duplicate");
    let mut presets = dir.open();
    let rules = format!("# keep\n{KEYBOARD}\nallow id 1234:5678 future-clause \"x\"\n");
    let id = presets.create("Home", &rules).unwrap();
    let copy = presets.duplicate(&id, "Home copy").unwrap();
    assert_ne!(copy, id);
    let again = dir.open();
    assert_eq!(again.presets().len(), 2);
    assert_eq!(again.get(&copy).unwrap().name(), "Home copy");
    assert_eq!(again.get(&copy).unwrap().text(), rules);
    assert_eq!(again.get(&id).unwrap().name(), "Home");
    assert_eq!(again.get(&id).unwrap().text(), rules);
}

#[test]
fn delete_removes_the_file_and_a_second_delete_finds_nothing() {
    let dir = Dir::new("delete");
    let mut presets = dir.open();
    let id = presets.create("Home", "").unwrap();
    presets.delete(&id).unwrap();
    assert!(!dir.file(&id).exists());
    assert_eq!(dir.open().presets(), []);
    assert_eq!(presets.delete(&id), Err(Error::NotFound));
    assert_eq!(presets.rename(&id, "x"), Err(Error::NotFound));
    assert_eq!(presets.duplicate(&id, "x"), Err(Error::NotFound));
}

#[test]
fn set_rules_replaces_the_rules_and_keeps_the_name() {
    let dir = Dir::new("set-rules");
    let mut presets = dir.open();
    let id = presets.create("Home", KEYBOARD).unwrap();
    presets.set_rules(&id, STICK).unwrap();
    let again = dir.open();
    assert_eq!(again.get(&id).unwrap().name(), "Home");
    assert_eq!(again.get(&id).unwrap().rule_count(), 1);
    assert!(again.get(&id).unwrap().text().contains("Stick"));
}

#[test]
fn presets_are_listed_by_name_without_regard_to_case() {
    let dir = Dir::new("order");
    let mut presets = dir.open();
    presets.create("travel", "").unwrap();
    presets.create("Home", "").unwrap();
    presets.create("Office", "").unwrap();
    let names = |p: &Presets| {
        p.presets()
            .iter()
            .map(|p| p.name().to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(names(&presets), ["Home", "Office", "travel"]);
    assert_eq!(names(&dir.open()), ["Home", "Office", "travel"]);
}

#[test]
fn names_are_checked() {
    let dir = Dir::new("names");
    let mut presets = dir.open();
    let id = presets.create("  Home  ", "").unwrap();
    assert_eq!(presets.get(&id).unwrap().name(), "Home");
    for (name, problem) in [
        ("", NameProblem::Empty),
        ("   ", NameProblem::Empty),
        ("a\nb", NameProblem::Invalid),
        ("a\u{7}b", NameProblem::Invalid),
        (&"x".repeat(NAME_LIMIT + 1), NameProblem::Invalid),
        ("home", NameProblem::Taken),
        (" HOME ", NameProblem::Taken),
    ] {
        assert_eq!(presets.name_problem(name, None), Some(problem), "{name:?}");
        assert_eq!(
            presets.create(name, ""),
            Err(Error::Name(problem)),
            "{name:?}"
        );
    }
    assert_eq!(presets.name_problem("Home", Some(&id)), None);
    assert_eq!(presets.name_problem(&"x".repeat(NAME_LIMIT), None), None);
    let other = presets.create("Office", "").unwrap();
    assert_eq!(
        presets.rename(&other, "home"),
        Err(Error::Name(NameProblem::Taken))
    );
    assert_eq!(dir.open().presets().len(), 2);
}

#[test]
fn ids_are_file_names_and_never_collide() {
    let dir = Dir::new("ids");
    let mut presets = dir.open();
    assert_eq!(presets.create("Home dock", "").unwrap(), "home-dock");
    assert_eq!(presets.create("Home-dock!", "").unwrap(), "home-dock-2");
    assert_eq!(presets.create("☕☕", "").unwrap(), "preset");
    assert_eq!(presets.create("../../etc/x", "").unwrap(), "etc-x");
    let long = presets.create(&"a".repeat(NAME_LIMIT), "").unwrap();
    assert_eq!(long.len(), ID_LIMIT);
    // an id is free again after a delete, and a file that is not listed still holds its id
    presets.delete("home-dock").unwrap();
    fs::write(dir.file("home-dock"), "anything").unwrap();
    assert_eq!(presets.create("Home dock", "").unwrap(), "home-dock-3");
    assert_eq!(
        fs::read_to_string(dir.file("home-dock")).unwrap(),
        "anything"
    );
}

#[test]
fn a_corrupt_file_is_reported_and_left_untouched() {
    let dir = Dir::new("corrupt");
    dir.put("broken", b"name = \"Broken\n");
    let good = dir.open().create("Good", KEYBOARD).unwrap();
    let presets = dir.open();
    assert_eq!(presets.presets().len(), 1);
    assert_eq!(presets.get(&good).unwrap().rule_count(), 1);
    let [damaged] = presets.damaged() else {
        panic!("{:?}", presets.damaged());
    };
    assert_eq!(damaged.id, "broken");
    assert_eq!(damaged.path, dir.file("broken"));
    assert!(matches!(damaged.problem, Problem::Unreadable(_)));
    assert_eq!(
        fs::read(dir.file("broken")).unwrap(),
        b"name = \"Broken\n".to_vec()
    );
}

#[test]
fn a_new_preset_never_takes_the_path_of_a_damaged_file() {
    let dir = Dir::new("damaged-id");
    dir.put("home", b"not toml at all");
    let mut presets = dir.open();
    assert_eq!(presets.create("Home", "").unwrap(), "home-2");
    assert_eq!(
        fs::read(dir.file("home")).unwrap(),
        b"not toml at all".to_vec()
    );
    // and it is still reported after a restart
    assert_eq!(dir.open().damaged().len(), 1);
}

#[test]
fn a_file_that_is_not_a_preset_this_version_knows_is_damaged() {
    let dir = Dir::new("shapes");
    dir.put("newer", b"version = 2\nname = \"N\"\nrules = \"\"\n");
    dir.put("no-version", b"name = \"N\"\nrules = \"\"\n");
    dir.put("no-name", b"version = 1\nrules = \"\"\n");
    dir.put("no-rules", b"version = 1\nname = \"N\"\n");
    dir.put("blank-name", b"version = 1\nname = \"  \"\nrules = \"\"\n");
    dir.put("binary", &[0xff, 0xfe, 0x00]);
    let presets = dir.open();
    assert_eq!(presets.presets(), []);
    let found: Vec<(&str, &Problem)> = presets
        .damaged()
        .iter()
        .map(|d| (d.id.as_str(), &d.problem))
        .collect();
    assert_eq!(found.len(), 6, "{found:?}");
    assert!(found.contains(&("newer", &Problem::Newer(2))));
    for (id, problem) in &found {
        if *id != "newer" {
            assert!(matches!(problem, Problem::Unreadable(_)), "{id}");
        }
    }
}

#[test]
fn a_key_this_version_does_not_know_is_ignored() {
    let dir = Dir::new("extra-key");
    dir.put(
        "a",
        b"version = 1\nname = \"A\"\nrules = \"\"\ncolor = \"red\"\n",
    );
    assert_eq!(dir.open().get("a").unwrap().name(), "A");
}

#[test]
fn other_files_in_the_directory_are_not_presets() {
    let dir = Dir::new("others");
    dir.put("a", b"version = 1\nname = \"A\"\nrules = \"\"\n");
    fs::write(dir.presets().join("a.tmp"), "half").unwrap();
    fs::write(dir.presets().join("notes.txt"), "x").unwrap();
    fs::create_dir_all(dir.presets().join("sub.toml")).unwrap();
    let presets = dir.open();
    assert_eq!(presets.presets().len(), 1);
    assert_eq!(presets.damaged(), []);
}

#[test]
fn without_a_home_directory_nothing_is_saved() {
    let mut presets = Presets::open(None);
    assert_eq!(presets.presets(), []);
    assert!(matches!(presets.problem(), Some(Problem::Unwritable(_))));
    assert!(matches!(
        presets.create("Home", ""),
        Err(Error::Unwritable(_))
    ));
    assert_eq!(presets.presets(), []);
}

#[test]
fn a_directory_that_cannot_be_listed_is_reported() {
    let dir = Dir::new("not-a-dir");
    fs::write(dir.presets(), "a file where the directory should be").unwrap();
    let mut presets = dir.open();
    assert!(matches!(presets.problem(), Some(Problem::Unreadable(_))));
    assert!(matches!(
        presets.create("Home", ""),
        Err(Error::Unwritable(_))
    ));
}

#[test]
fn a_failed_write_changes_nothing() {
    let dir = Dir::new("failed-write");
    let mut presets = dir.open();
    let id = presets.create("Home", KEYBOARD).unwrap();
    // a directory where the file goes makes the rename over it fail
    fs::remove_file(dir.file(&id)).unwrap();
    fs::create_dir(dir.file(&id)).unwrap();
    assert!(matches!(
        presets.rename(&id, "Other"),
        Err(Error::Unwritable(_))
    ));
    assert_eq!(presets.get(&id).unwrap().name(), "Home");
    assert!(matches!(presets.delete(&id), Err(Error::Unwritable(_))));
    assert!(presets.get(&id).is_some());
}

#[test]
fn generated_rules_allow_the_allowed_devices_and_no_other() {
    let devices = vec![
        device(3, DeviceTarget::Block, STICK),
        device(2, DeviceTarget::Allow, KEYBOARD),
        device(
            4,
            DeviceTarget::Reject,
            "allow id dead:beef name \"Evil\" hash \"E\"",
        ),
        // the same unit twice gives one rule
        device(5, DeviceTarget::Allow, KEYBOARD),
    ];
    let rules = rules_for_devices(&devices);
    assert_eq!(rules.len(), 1);
    assert_eq!(rules[0].to_string(), KEYBOARD);
}

#[test]
fn a_preset_from_devices_is_saved_with_its_generated_rules() {
    let dir = Dir::new("generate");
    let devices = vec![device(1, DeviceTarget::Allow, KEYBOARD)];
    let mut presets = dir.open();
    let id = presets.create_from_devices("This desk", &devices).unwrap();
    let again = dir.open();
    let preset = again.get(&id).unwrap();
    assert_eq!(preset.name(), "This desk");
    assert_eq!(preset.text(), format!("{KEYBOARD}\n"));
}

#[test]
fn the_connected_devices_come_from_the_daemon() {
    let daemon = FakeDaemon::new();
    let handle = daemon.plug(PluggedDevice::new(0x046d, 0xc31c, "USB Keyboard"));
    let devices = block_on(from_connected(&daemon)).unwrap();
    assert_eq!(devices.len(), 1);
    assert_eq!(devices[0].handle, handle);
}
