use std::path::PathBuf;

use futures_executor::block_on;

use super::*;
use crate::daemon::{DeviceHandle, FakeDaemon, PluggedDevice};
use crate::rule::{SET_MAX_BYTES, SET_MAX_RULES, parse_rule};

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

    /// The state file, which notes the drafts of saved presets: not created yet.
    fn state(&self) -> PathBuf {
        self.0.join("state.toml")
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
        unreadable: None,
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
        "allow id 1234:ABCD name \"a\"\n",
        "the id stays as written: lower-casing it would make another rule (#127)"
    );
}

#[test]
fn quotes_backslashes_and_other_scripts_in_a_name_and_in_rules_round_trip() {
    let dir = Dir::new("text");
    let rules = "allow id 1234:5678 name \"say \\\"hi\\\" \\\\ \\xc3\\xa9\"\n";
    let id = dir.open().create("Büro 'zwei' \\ ☕", rules).unwrap();
    let again = dir.open();
    let preset = again.get(&id).unwrap();
    assert_eq!(preset.name(), "Büro 'zwei' \\ ☕");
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
        // a prompt shows each of these as "Home dock" (ADR 0022)
        ("Home\u{a0}dock", NameProblem::Invalid),
        ("Home \u{200b}dock", NameProblem::Invalid),
        ("Home  dock", NameProblem::Invalid),
        ("Home\tdock", NameProblem::Invalid),
        // the prompt's own quotes and parentheses: a name could close them and go on
        (
            "Travel” to the USB policy (0 rules added",
            NameProblem::Invalid,
        ),
        ("“x", NameProblem::Invalid),
        ("Home \"dock\"", NameProblem::Invalid),
        ("Home (dock)", NameProblem::Invalid),
        ("Home\u{fe0f}", NameProblem::Invalid),
        ("Home\u{3164}dock", NameProblem::Invalid),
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
    dir.put("newer", b"version = 3\nname = \"N\"\nrules = \"\"\n");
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
    assert!(found.contains(&("newer", &Problem::Newer(3))));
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

// Import and export (#26).

impl Dir {
    fn outside(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.0.join(name);
        fs::write(&path, bytes).unwrap();
        path
    }
}

#[test]
fn imports_a_rule_file_as_a_preset_named_from_the_stem() {
    let dir = Dir::new("import-name");
    let file = dir.outside(
        "Office desk.rules",
        format!("# mine\n{KEYBOARD}\n\n{STICK}\n").as_bytes(),
    );
    let mut presets = dir.open();
    let id = presets.import(&file).unwrap();
    let preset = presets.get(&id).unwrap();
    assert_eq!(preset.name(), "Office desk");
    assert_eq!(preset.rule_count(), 2);
    assert!(preset.text().starts_with("# mine\n"));
    assert_eq!(dir.open().get(&id).unwrap().rule_count(), 2);
}

#[test]
fn import_numbers_a_name_that_is_taken() {
    let dir = Dir::new("import-dup");
    let file = dir.outside("home.conf", STICK.as_bytes());
    let mut presets = dir.open();
    let first = presets.import(&file).unwrap();
    let second = presets.import(&file).unwrap();
    let third = presets.import(&file).unwrap();
    assert_eq!(presets.get(&first).unwrap().name(), "home");
    assert_eq!(presets.get(&second).unwrap().name(), "home 2");
    assert_eq!(presets.get(&third).unwrap().name(), "home 3");
    // the prompt's quotes and parentheses never come from a file name
    let odd = dir.outside("Dock (“work”).conf", STICK.as_bytes());
    let id = presets.import(&odd).unwrap();
    assert_eq!(presets.get(&id).unwrap().name(), "Dock work");
}

#[test]
fn import_names_the_line_column_and_token_of_a_bad_rule() {
    let dir = Dir::new("import-bad");
    let file = dir.outside("bad.rules", format!("{STICK}\nallow id zzzz\n").as_bytes());
    let mut presets = dir.open();
    let Err(ImportError::Invalid(error)) = presets.import(&file) else {
        panic!("not rejected");
    };
    assert_eq!(error.line, 2);
    assert!(error.column > 1);
    assert_eq!(error.token, "zzzz");
    assert_eq!(presets.presets(), []);
    let text = ImportError::Invalid(error).to_string();
    assert!(text.contains("line 2") && text.contains("zzzz"), "{text}");
}

#[test]
fn import_rejects_a_fifo_without_waiting() {
    let dir = Dir::new("import-fifo");
    let path = dir.0.join("pipe.rules");
    assert!(
        std::process::Command::new("mkfifo")
            .arg(&path)
            .status()
            .unwrap()
            .success()
    );
    assert_eq!(dir.open().import(&path), Err(ImportError::NotRegular));
    assert_eq!(read_text(&dir.0), Err(ImportError::NotRegular));
}

#[test]
fn import_rejects_text_over_the_byte_cap() {
    let dir = Dir::new("import-big");
    let at_cap = dir.outside("cap.rules", &vec![b'#'; SET_MAX_BYTES]);
    assert!(read_text(&at_cap).is_ok());
    let over = dir.outside("big.rules", &vec![b'#'; SET_MAX_BYTES + 1]);
    assert_eq!(dir.open().import(&over), Err(ImportError::TooLarge));
}

#[test]
fn import_rejects_more_rules_than_the_cap() {
    let dir = Dir::new("import-many");
    let rule = "allow\n";
    let ok = dir.outside("ok.rules", rule.repeat(SET_MAX_RULES).as_bytes());
    let mut presets = dir.open();
    assert!(presets.import(&ok).is_ok());
    let many = dir.outside("many.rules", rule.repeat(SET_MAX_RULES + 1).as_bytes());
    assert_eq!(presets.import(&many), Err(ImportError::TooManyRules));
}

#[test]
fn import_rejects_invalid_utf8_and_nul() {
    let dir = Dir::new("import-bytes");
    let bad = dir.outside("bad.rules", b"allow \xff\xfe\n");
    let nul = dir.outside("nul.rules", b"allow\n\0\n");
    let mut presets = dir.open();
    assert_eq!(presets.import(&bad), Err(ImportError::NotUtf8));
    assert_eq!(presets.import(&nul), Err(ImportError::Nul));
    assert_eq!(
        presets
            .import(&dir.0.join("missing.rules"))
            .unwrap_err()
            .key(),
        "unreadable"
    );
}

#[test]
fn export_then_import_gives_the_same_rules() {
    let dir = Dir::new("round-trip");
    let mut presets = dir.open();
    let id = presets
        .create("Desk", &format!("# note\n{KEYBOARD}\n{STICK}\n"))
        .unwrap();
    let out = dir.0.join("desk.rules");
    presets.export(&id, &out).unwrap();
    let text = fs::read_to_string(&out).unwrap();
    assert!(text.ends_with('\n'));
    let parsed = parse_strict(&text).unwrap();
    assert_eq!(
        parsed.rules().collect::<Vec<_>>(),
        presets.get(&id).unwrap().rules().collect::<Vec<_>>()
    );
    let again = presets.import(&out).unwrap();
    assert_eq!(presets.get(&again).unwrap().name(), "desk 2");
    assert_eq!(
        presets.get(&again).unwrap().rules().collect::<Vec<_>>(),
        presets.get(&id).unwrap().rules().collect::<Vec<_>>()
    );
    assert_eq!(presets.export("nope", &out), Err(Error::NotFound));
}

#[test]
fn an_oversize_preset_file_is_damaged_not_dropped() {
    let dir = Dir::new("load-big");
    let mut bytes = b"version = 1\nname = \"Big\"\nrules = \"\"\n# ".to_vec();
    bytes.resize(SET_MAX_BYTES + 10, b'x');
    dir.put("big", &bytes);
    let presets = dir.open();
    assert_eq!(presets.presets(), []);
    let [damaged] = presets.damaged() else {
        panic!("not listed");
    };
    assert_eq!(damaged.id, "big");
    assert!(matches!(damaged.problem, Problem::Unreadable(_)));
    assert!(dir.file("big").exists());
}

#[test]
fn a_preset_file_with_too_many_rules_is_damaged() {
    let dir = Dir::new("load-many");
    let text = "allow\n".repeat(SET_MAX_RULES + 1);
    let file = PresetFile {
        version: 1,
        name: "Many".to_owned(),
        rules: text,
        disabled: Vec::new(),
    };
    dir.put("many", toml::to_string(&file).unwrap().as_bytes());
    assert_eq!(dir.open().damaged().len(), 1);
}

#[test]
fn the_file_dialogs_patterns_are_the_ones_the_filters_words_list() {
    use crate::text::pages::{Fixed, presets::Fixed as PresetsFixed};
    use crate::text::{Message, Text};
    let said = |fixed| Text::english().show(&Message::Fixed(fixed)).text;
    let rules = said(Fixed::Presets(PresetsFixed::RuleFiles));
    let conf = said(Fixed::Presets(PresetsFixed::ConfFiles));
    assert!(
        rules.contains(&format!("({})", IMPORT_PATTERNS.join(" "))),
        "{rules}"
    );
    assert!(
        conf.contains(&format!("({})", EXPORT_PATTERNS.join(" "))),
        "{conf}"
    );
    assert_eq!(EXPORT_PATTERNS, [format!("*.{EXPORT_EXTENSION}")]);
}

#[test]
fn an_exported_file_name_reads_back_as_the_preset_name() {
    assert_eq!(export_file_name("Home dock"), "Home dock.conf");
    assert_eq!(export_file_name("a/b\\c\td"), "a-b-c-d.conf");
    assert_eq!(export_file_name(".hidden"), "hidden.conf");
    assert_eq!(export_file_name("  "), "preset.conf");
    let dir = Dir::new("export-name");
    let mut presets = dir.open();
    let id = presets
        .create("Travel: café", &format!("{STICK}\n"))
        .unwrap();
    let out = dir.0.join(export_file_name("Travel: café"));
    presets.export(&id, &out).unwrap();
    let mut elsewhere = Presets::open(Some(dir.0.join("other")));
    let again = elsewhere.import(&out).unwrap();
    assert_eq!(elsewhere.get(&again).unwrap().name(), "Travel: café");
}

#[test]
fn a_preset_with_a_line_that_is_not_a_rule_is_not_exported() {
    let dir = Dir::new("export-unparsed");
    let mut presets = dir.open();
    let id = presets
        .create("Odd", &format!("{STICK}\nallow frobnicate 1\n"))
        .unwrap();
    let out = dir.0.join("odd.conf");
    assert_eq!(presets.export(&id, &out), Err(Error::Unparsed(1)));
    assert!(!out.exists());
    assert_eq!(Error::Unparsed(1).key(), "unparsed");
    assert_eq!(Error::Unparsed(1).detail(), "1");
}

#[test]
fn import_errors_carry_the_words_the_page_shows() {
    let dir = Dir::new("import-detail");
    let file = dir.outside("bad.conf", b"allow\nblock nmae \"x\"\n");
    let error = dir.open().import(&file).unwrap_err();
    assert_eq!(error.key(), "invalidRule");
    assert!(
        error.detail().starts_with("line 2, column 7:") && error.detail().contains("`nmae`"),
        "{}",
        error.detail()
    );
    let missing = dir.open().import(&dir.0.join("gone.conf")).unwrap_err();
    assert!(
        missing.detail().contains("gone.conf"),
        "{}",
        missing.detail()
    );
    assert_eq!(ImportError::TooLarge.detail(), "");
    assert_eq!(
        ImportError::Preset(Error::Unwritable("disk full".to_owned())).detail(),
        "disk full"
    );
}

mod disabled {
    use super::*;

    const TEXT: &str = "# top\nallow id 0001:0001\n# off: allow id 0002:0002\n\n# off: block id 0003:0003\nallow id 0004:0004\n";

    #[test]
    fn disabled_rules_are_stored_apart_in_version_2_and_come_back_in_place() {
        let dir = Dir::new("disabled-store");
        let mut presets = dir.open();
        let id = presets.create("Home", TEXT).unwrap();
        let stored = fs::read_to_string(dir.file(&id)).unwrap();
        assert!(stored.contains("version = 2"), "{stored}");
        assert!(!stored.contains("# off"), "{stored}");
        let preset = dir.open().get(&id).cloned().unwrap();
        assert_eq!(preset.text(), TEXT);
        assert_eq!(preset.rule_count(), 2);
        assert_eq!(preset.disabled_count(), 2);
        assert_eq!(
            preset.rules().map(ToString::to_string).collect::<Vec<_>>(),
            ["allow id 0001:0001", "allow id 0004:0004"]
        );
    }

    #[test]
    fn a_preset_without_disabled_rules_stays_version_1() {
        let dir = Dir::new("disabled-v1");
        let mut presets = dir.open();
        let id = presets.create("Home", "allow id 0001:0001\n").unwrap();
        assert!(
            fs::read_to_string(dir.file(&id))
                .unwrap()
                .contains("version = 1")
        );
    }

    #[test]
    fn a_version_1_file_loads_and_ignores_a_disabled_key() {
        let dir = Dir::new("disabled-old");
        dir.put(
            "old",
            b"version = 1\nname = \"Old\"\nrules = \"allow id 0001:0001\\n\"\ndisabled = [{ line = 0, rule = \"block id 0002:0002\" }]\n",
        );
        let presets = dir.open();
        assert_eq!(presets.get("old").unwrap().disabled_count(), 0);
    }

    #[test]
    fn a_disabled_rule_that_is_not_a_rule_makes_the_file_damaged() {
        let dir = Dir::new("disabled-bad");
        dir.put(
            "bad",
            b"version = 2\nname = \"Bad\"\nrules = \"\"\ndisabled = [{ line = 0, rule = \"nonsense\" }]\n",
        );
        let presets = dir.open();
        assert!(presets.get("bad").is_none());
        assert_eq!(presets.damaged().len(), 1);
    }

    #[test]
    fn a_version_1_comment_that_looks_like_the_marker_stays_a_comment_through_an_edit() {
        let dir = Dir::new("disabled-comment");
        dir.put(
            "old",
            b"version = 1\nname = \"Old\"\nrules = \"# off: allow id 0001:0001\\nallow id 0002:0002\\nallow id 0003:0003\\n\"\n",
        );
        let mut presets = dir.open();
        assert_eq!(presets.get("old").unwrap().disabled_count(), 0);
        let mut document = presets.get("old").unwrap().document().clone();
        document.lines.remove(1);
        presets.set_document("old", document).unwrap();
        let again = dir.open();
        let preset = again.get("old").unwrap();
        assert_eq!(preset.disabled_count(), 0);
        assert_eq!(
            preset.text(),
            "# off: allow id 0001:0001\nallow id 0003:0003\n"
        );
        assert!(
            fs::read_to_string(dir.file("old"))
                .unwrap()
                .contains("version = 1")
        );
    }

    #[test]
    fn more_disabled_entries_than_the_cap_are_refused_before_they_are_parsed() {
        let dir = Dir::new("disabled-many");
        let file = PresetFile {
            version: 2,
            name: "Many".to_owned(),
            rules: String::new(),
            disabled: (0..=SET_MAX_RULES)
                .map(|_| DisabledRule {
                    line: 0,
                    rule: "not even a rule".to_owned(),
                })
                .collect(),
        };
        dir.put("many", toml::to_string(&file).unwrap().as_bytes());
        let presets = dir.open();
        let [damaged] = presets.damaged() else {
            panic!("not damaged");
        };
        // the cap, not the first entry, is the reason
        assert!(
            damaged.problem.detail().contains("more than"),
            "{:?}",
            damaged.problem
        );
    }

    #[test]
    fn disabled_and_enabled_rules_together_are_held_to_the_cap() {
        let dir = Dir::new("disabled-sum");
        let file = PresetFile {
            version: 2,
            name: "Sum".to_owned(),
            rules: "allow\n".repeat(SET_MAX_RULES),
            disabled: vec![DisabledRule {
                line: 0,
                rule: "block".to_owned(),
            }],
        };
        dir.put("sum", toml::to_string(&file).unwrap().as_bytes());
        assert_eq!(dir.open().damaged().len(), 1);
    }

    #[test]
    fn a_cap_sized_set_of_disabled_rules_loads_in_place() {
        let dir = Dir::new("disabled-cap");
        let file = PresetFile {
            version: 2,
            name: "Cap".to_owned(),
            rules: String::new(),
            disabled: (0..SET_MAX_RULES)
                .map(|n| DisabledRule {
                    line: n,
                    rule: "allow".to_owned(),
                })
                .collect(),
        };
        dir.put("cap", toml::to_string(&file).unwrap().as_bytes());
        let presets = dir.open();
        assert_eq!(presets.get("cap").unwrap().disabled_count(), SET_MAX_RULES);
    }

    #[test]
    fn a_disabled_rule_that_is_a_comment_or_has_a_line_break_makes_the_file_damaged() {
        for (n, rule) in [
            "# a comment",
            "allow id 0001:0001\nallow id 0002:0002",
            "allow id 1:1\r",
        ]
        .into_iter()
        .enumerate()
        {
            let dir = Dir::new(&format!("disabled-shape-{n}"));
            let file = PresetFile {
                version: 2,
                name: "Bad".to_owned(),
                rules: String::new(),
                disabled: vec![DisabledRule {
                    line: 0,
                    rule: rule.to_owned(),
                }],
            };
            dir.put("bad", toml::to_string(&file).unwrap().as_bytes());
            assert_eq!(dir.open().damaged().len(), 1, "{rule:?}");
        }
    }

    #[test]
    fn disabled_rules_are_put_back_in_their_places_by_one_merge() {
        let doc = rule::Document::parse("a\nb\nc\n");
        let r = |t: &str| parse_rule(t).unwrap();
        let merged = doc.with_disabled(vec![
            (4, r("allow id 0004:0004")),
            (0, r("allow id 0001:0001")),
            (9, r("allow id 0009:0009")),
        ]);
        assert_eq!(
            merged.to_string(),
            "# off: allow id 0001:0001\na\nb\nc\n# off: allow id 0004:0004\n# off: allow id 0009:0009\n"
        );
    }

    #[test]
    fn a_newer_version_is_still_damaged() {
        let dir = Dir::new("disabled-v3");
        dir.put("new", b"version = 3\nname = \"New\"\nrules = \"\"\n");
        assert_eq!(dir.open().damaged().len(), 1);
    }

    #[test]
    fn a_preset_of_only_disabled_rules_round_trips() {
        let dir = Dir::new("disabled-all");
        let mut presets = dir.open();
        let id = presets
            .create(
                "Off",
                "# off: allow id 0001:0001\n# off: allow id 0002:0002\n",
            )
            .unwrap();
        let preset = dir.open().get(&id).cloned().unwrap();
        assert_eq!(preset.rule_count(), 0);
        assert_eq!(preset.disabled_count(), 2);
        assert_eq!(
            preset.text(),
            "# off: allow id 0001:0001\n# off: allow id 0002:0002\n"
        );
    }

    #[test]
    fn export_writes_disabled_rules_as_comments_and_import_turns_them_off_again() {
        let dir = Dir::new("disabled-export");
        let mut presets = dir.open();
        let id = presets.create("Home", TEXT).unwrap();
        let out = dir.0.join("home.conf");
        presets.export(&id, &out).unwrap();
        assert_eq!(fs::read_to_string(&out).unwrap(), TEXT);
        let copy = presets.import(&out).unwrap();
        assert_eq!(presets.get(&copy).unwrap().disabled_count(), 2);
    }

    #[test]
    fn duplicate_keeps_the_disabled_rules() {
        let dir = Dir::new("disabled-dup");
        let mut presets = dir.open();
        let id = presets.create("Home", TEXT).unwrap();
        let copy = presets.duplicate(&id, "Copy").unwrap();
        assert_eq!(presets.get(&copy).unwrap().text(), TEXT);
    }
}

/// Drafts over the helper's store (ADR 0020).
mod drafts {
    use super::*;

    fn saved(presets: &[(&str, &str, &str)]) -> Saved {
        Saved {
            presets: presets
                .iter()
                .map(|(id, name, rules)| Preset::from_text(id, name, rules))
                .collect(),
            damaged: vec![Damaged {
                id: "broken".to_owned(),
                path: PathBuf::from("/var/lib/usbguard-gui/presets/broken.toml"),
                problem: Problem::Unreadable("not TOML".to_owned()),
                saved: true,
            }],
        }
    }

    /// A store with two presets and a file that is not used, `broken`.
    pub(super) fn store() -> Saved {
        saved(&[("home", "Home", KEYBOARD), ("travel", "Travel", STICK)])
    }

    #[test]
    fn without_a_store_every_file_is_a_preset_that_applies_as_it_is() {
        let dir = Dir::new("drafts-none");
        let id = dir.open().create("Home", KEYBOARD).unwrap();
        let presets = Presets::open_with(Some(dir.presets()), None, Some(dir.state()));
        assert!(!presets.has_store());
        assert!(!presets.unsaved(&id));
        assert_eq!(presets.saved_copy(&id), presets.get(&id));
        assert_eq!(presets.save_request(&id), None);
    }

    #[test]
    fn a_saved_preset_without_a_draft_is_the_store_s_copy() {
        let dir = Dir::new("drafts-saved");
        let presets = Presets::open_with(Some(dir.presets()), Some(store()), Some(dir.state()));
        assert!(presets.has_store());
        let names: Vec<&str> = presets.presets().iter().map(Preset::name).collect();
        assert_eq!(names, ["Home", "Travel"]);
        assert!(presets.is_saved("home"));
        assert!(!presets.unsaved("home"));
        assert_eq!(presets.saved_copy("home"), presets.get("home"));
        assert_eq!(presets.save_request("home"), None, "nothing to save");
        assert_eq!(presets.damaged().len(), 1);
        assert!(presets.damaged()[0].saved);
    }

    #[test]
    fn an_edit_of_a_saved_preset_is_a_draft_until_it_is_saved() {
        let dir = Dir::new("drafts-edit");
        let mut presets = Presets::open_with(Some(dir.presets()), Some(store()), Some(dir.state()));
        presets
            .set_document(
                "home",
                rule::Document::parse(&format!("{KEYBOARD}\n{STICK}\n")),
            )
            .unwrap();
        assert!(presets.unsaved("home"));
        assert_eq!(presets.get("home").unwrap().rule_count(), 2);
        assert_eq!(
            presets.saved_copy("home").unwrap().rule_count(),
            1,
            "the store's copy"
        );
        // read again: the draft is the file, the name the store's
        let presets = Presets::open_with(Some(dir.presets()), Some(store()), Some(dir.state()));
        assert!(presets.unsaved("home"));
        assert_eq!(presets.get("home").unwrap().name(), "Home");
        assert_eq!(
            presets.save_request("home"),
            Some((
                "home".to_owned(),
                "Home".to_owned(),
                format!("{KEYBOARD}\n{STICK}\n")
            ))
        );
    }

    #[test]
    fn a_draft_whose_saved_preset_was_renamed_shows_the_stored_name() {
        let dir = Dir::new("drafts-renamed");
        note(&dir, "home");
        dir.put(
            "home",
            b"version = 1\nname = \"Old name\"\nrules = \"allow\"\n",
        );
        let presets = Presets::open_with(Some(dir.presets()), Some(store()), Some(dir.state()));
        assert_eq!(presets.get("home").unwrap().name(), "Home");
        assert_eq!(presets.save_request("home").unwrap().1, "Home");
    }

    #[test]
    fn a_preset_never_saved_is_a_draft_that_cannot_be_applied() {
        let dir = Dir::new("drafts-new");
        let id = dir.open().create("Office", KEYBOARD).unwrap();
        let presets = Presets::open_with(Some(dir.presets()), Some(store()), Some(dir.state()));
        assert!(presets.unsaved(&id));
        assert!(!presets.is_saved(&id));
        assert_eq!(presets.saved_copy(&id), None);
        assert_eq!(
            presets.save_request(&id),
            Some((String::new(), "Office".to_owned(), KEYBOARD.to_owned()))
        );
        assert_eq!(presets.saved_copies().count(), 2);
    }

    #[test]
    fn new_drafts_take_neither_a_saved_name_nor_a_saved_id() {
        let dir = Dir::new("drafts-ids");
        let mut presets = Presets::open_with(Some(dir.presets()), Some(store()), Some(dir.state()));
        assert_eq!(presets.name_problem("home", None), Some(NameProblem::Taken));
        let id = presets.create("Home!", "").unwrap();
        assert_eq!(id, "home-2");
        let id = presets.create("Broken", "").unwrap();
        assert_eq!(id, "broken-2", "a damaged saved file keeps its id");
    }

    #[test]
    fn discarding_a_draft_goes_back_to_the_store_s_copy_or_drops_a_new_preset() {
        let dir = Dir::new("drafts-discard");
        let mut presets = Presets::open_with(Some(dir.presets()), Some(store()), Some(dir.state()));
        presets.set_rules("home", STICK).unwrap();
        let id = presets.create("Office", KEYBOARD).unwrap();
        presets.discard("home").unwrap();
        assert!(!presets.unsaved("home"));
        assert_eq!(presets.get("home"), presets.saved_copy("home"));
        assert!(!dir.file("home").exists());
        presets.discard(&id).unwrap();
        assert_eq!(presets.get(&id), None);
        assert_eq!(presets.discard("travel"), Err(Error::NotFound), "no draft");
    }

    #[test]
    fn a_store_not_known_yet_saves_and_applies_nothing() {
        let dir = Dir::new("drafts-unknown");
        let id = dir.open().create("Home", KEYBOARD).unwrap();
        let presets = Presets::open_with(
            Some(dir.presets()),
            Some(Saved::default()),
            Some(dir.state()),
        );
        assert!(presets.has_store());
        assert!(presets.unsaved(&id));
        assert_eq!(presets.saved_copy(&id), None);
    }

    /// Notes in the state file that the draft `id` was made from its saved copy.
    fn note(dir: &Dir, id: &str) {
        File::<State>::open(Some(dir.state()))
            .update(|s| s.saved_drafts.push(id.to_owned()))
            .unwrap();
    }

    #[test]
    fn a_file_with_a_saved_preset_s_id_not_made_from_it_is_a_preset_never_saved() {
        let dir = Dir::new("drafts-foreign");
        dir.put(
            "home",
            format!("version = 1\nname = \"Mine\"\nrules = '''{STICK}'''\n").as_bytes(),
        );
        let presets = Presets::open_with(Some(dir.presets()), Some(store()), Some(dir.state()));
        assert_eq!(
            presets.get("home"),
            presets.saved_copy("home"),
            "the saved one is untouched"
        );
        assert!(!presets.unsaved("home"));
        let mine = presets
            .presets()
            .iter()
            .find(|p| p.name() == "Mine")
            .unwrap();
        assert_eq!(mine.id(), "mine");
        assert!(!presets.is_saved("mine"));
        assert_eq!(
            presets.save_request("mine").unwrap().0,
            "",
            "Save makes a new preset"
        );
        assert!(!dir.file("home").exists());
        assert!(dir.file("mine").exists());
        // and an edit of the saved preset is its draft, noted
        let mut presets = presets;
        presets.set_rules("home", STICK).unwrap();
        let presets = Presets::open_with(Some(dir.presets()), Some(store()), Some(dir.state()));
        assert!(presets.unsaved("home"));
        assert_eq!(presets.save_request("home").unwrap().0, "home");
    }

    #[test]
    fn a_note_whose_draft_is_gone_is_dropped() {
        let dir = Dir::new("drafts-stale");
        note(&dir, "home");
        let _ = Presets::open_with(Some(dir.presets()), Some(store()), Some(dir.state()));
        assert_eq!(
            File::<State>::open(Some(dir.state()))
                .value()
                .saved_drafts
                .len(),
            0
        );
        dir.put("home", b"version = 1\nname = \"Planted\"\nrules = \"\"\n");
        let presets = Presets::open_with(Some(dir.presets()), Some(store()), Some(dir.state()));
        assert!(
            !presets.unsaved("home"),
            "a file put there later is not the saved preset's draft"
        );
    }

    #[test]
    fn a_saved_draft_goes_unless_it_changed_while_the_prompt_was_open() {
        let dir = Dir::new("drafts-discard-if");
        let mut presets = Presets::open_with(Some(dir.presets()), Some(store()), Some(dir.state()));
        presets.set_rules("home", STICK).unwrap();
        let (_, _, sent) = presets.save_request("home").unwrap();
        assert_eq!(presets.discard_if("home", "home", &sent), Ok(true));
        assert!(!dir.file("home").exists());

        let id = presets.create("Office", KEYBOARD).unwrap();
        let (_, _, sent) = presets.save_request(&id).unwrap();
        presets.set_rules(&id, STICK).unwrap();
        assert_eq!(presets.discard_if(&id, "office-2", &sent), Ok(false));
        assert!(!dir.file(&id).exists());
        assert!(
            dir.file("office-2").exists(),
            "kept as a draft of the new id"
        );
        assert_eq!(
            File::<State>::open(Some(dir.state())).value().saved_drafts,
            ["office-2"]
        );
        let mut saved = store();
        saved
            .presets
            .push(Preset::from_text("office-2", "Office", KEYBOARD));
        let presets = Presets::open_with(Some(dir.presets()), Some(saved), Some(dir.state()));
        assert!(presets.unsaved("office-2"));
        assert_eq!(presets.get("office-2").unwrap().text(), STICK);
    }
}

mod listing {
    use super::*;
    use crate::presets::{ApplyFacts, ListRow};

    /// The list with nothing known of the rest of the window.
    fn listed(presets: &Presets) -> Vec<ListRow> {
        presets.rows(&ApplyFacts::default().context(false), &[])
    }

    #[test]
    fn the_list_has_the_presets_then_the_files_that_are_not_used() {
        let dir = Dir::new("listing");
        let mut presets = dir.open();
        let id = presets.create("Desk", "allow id 046d:c31c\n").unwrap();
        fs::write(dir.file("broken"), "not toml at all = = =").unwrap();
        let presets = dir.open();
        let rows = listed(&presets);
        assert_eq!(rows.len(), 2, "{rows:?}");
        assert_eq!(
            (rows[0].id.as_str(), rows[0].name.as_str()),
            (id.as_str(), "Desk")
        );
        assert_eq!(rows[0].rule_count, 1);
        assert!(!rows[0].damaged() && !rows[0].unsaved);
        assert_eq!(rows[1].id, "broken");
        assert!(rows[1].damaged());
        // a damaged file is no preset: it has no place for a page to jump to
        assert_eq!(presets.row_of(&id), Some(0));
        assert_eq!(presets.row_of("broken"), None);
        assert_eq!(presets.row_of("none"), None);
        assert_eq!(presets.unsaved_count(), 0);
    }

    #[test]
    fn discard_is_offered_for_a_saved_preset_with_a_draft_only() {
        let dir = Dir::new("listing-discard");
        let fresh = dir.open().create("Office", KEYBOARD).unwrap();
        let mut presets = Presets::open_with(
            Some(dir.presets()),
            Some(drafts::store()),
            Some(dir.state()),
        );
        let offers = |presets: &Presets, id: &str| {
            listed(presets)
                .into_iter()
                .find(|row| row.id == id)
                .map(|row| row.can_discard)
        };
        // a preset never saved is only its draft: there is nothing to go back to
        assert_eq!(offers(&presets, &fresh), Some(false));
        // a saved preset with no changes has nothing to discard
        assert_eq!(offers(&presets, "home"), Some(false));
        presets
            .set_document(
                "home",
                rule::Document::parse(&format!("{KEYBOARD}\n{STICK}\n")),
            )
            .unwrap();
        assert_eq!(offers(&presets, "home"), Some(true));
        // a file that is not used is no preset
        assert_eq!(offers(&presets, "broken"), Some(false));
    }

    #[test]
    fn the_page_says_one_thing_it_waits_for_the_devices_first() {
        use crate::presets::Busy;
        assert_eq!(Busy::of(false, false, false), None);
        assert_eq!(Busy::of(true, true, true), Some(Busy::ReadingDevices));
        assert_eq!(Busy::of(false, true, true), Some(Busy::Working));
        assert_eq!(Busy::of(false, false, true), Some(Busy::ReadingSaved));
    }

    #[test]
    fn a_row_says_how_its_preset_stands_in_the_window() {
        use crate::active::Status;
        use crate::presets::{ApplyHint, ApplyOffer};
        use crate::protection::Protection;
        let dir = Dir::new("listing-standing");
        let mut presets = dir.open();
        let desk = presets.create("Desk", "allow id 046d:c31c\n").unwrap();
        let open = presets.create("Open", "allow\n").unwrap();
        fs::write(dir.file("broken"), "not toml at all = = =").unwrap();
        let presets = dir.open();
        let facts = ApplyFacts {
            connected: true,
            protection: Some(Protection::Protected),
            busy: false,
            active_id: desk.clone(),
            active_status: Status::Modified,
        };
        let unreviewed = [open.clone(), "broken".to_owned()];
        let rows = presets.rows(&facts.context(true), &unreviewed);
        let [first, second, broken] = rows.as_slice() else {
            panic!("{rows:?}");
        };
        assert_eq!(
            (first.id.as_str(), second.id.as_str()),
            (desk.as_str(), open.as_str())
        );
        // the active preset the live policy has moved away from: Apply puts it back
        assert!(first.active && first.modified && !first.not_reviewed && !first.warns());
        assert!(first.can_export && !broken.can_export);
        assert_eq!(
            first.apply,
            ApplyOffer {
                enabled: true,
                hint: None
            }
        );
        // an imported preset with a broad rule carries the warning until it is applied
        assert!(!second.active && !second.modified && second.not_reviewed);
        assert_eq!(second.broad_count, 1);
        assert!(second.warns());
        assert!(second.apply.enabled);
        // a file that is not used is no preset: it warns, and is never active, reviewed or applied
        assert!(broken.warns() && !broken.active && !broken.not_reviewed);
        assert_eq!(broken.apply, ApplyOffer::default());

        // in effect: the active one is not modified and has nothing to apply; not reviewed without a broad
        // rule is no warning
        let in_effect = ApplyFacts {
            active_status: Status::Active,
            ..facts.clone()
        };
        let rows = presets.rows(&in_effect.context(true), std::slice::from_ref(&desk));
        assert!(rows[0].active && !rows[0].modified && !rows[0].apply.enabled);
        assert!(rows[0].not_reviewed && !rows[0].warns());
        // while Paused every row says to end it first
        let paused = ApplyFacts {
            protection: Some(Protection::Paused),
            ..facts
        };
        for row in &presets.rows(&paused.context(true), &[])[..2] {
            assert_eq!(
                row.apply,
                ApplyOffer {
                    enabled: false,
                    hint: Some(ApplyHint::EndPausedFirst)
                }
            );
        }
        // with nothing known of the window no preset is active
        assert!(
            listed(&presets)
                .iter()
                .all(|row| !row.active && !row.apply.enabled)
        );
    }

    #[test]
    fn a_draft_is_counted_and_reviewed_against_its_saved_copy() {
        let dir = Dir::new("listing-drafts");
        let saved = Saved {
            presets: vec![Preset::from_text("desk", "Desk", "allow id 046d:c31c\n")],
            damaged: Vec::new(),
        };
        let mut presets = Presets::open_with(Some(dir.presets()), Some(saved), Some(dir.state()));
        assert_eq!(presets.save_review("desk"), None, "no draft");
        assert_eq!(presets.save_all_review(), []);
        presets
            .set_rules("desk", "allow id 046d:c31c\nblock id 1234:5678\n")
            .unwrap();
        let review = presets.save_review("desk").expect("a draft");
        assert_eq!(review.name, "Desk");
        assert!(review.saved);
        assert_eq!(review.diff.added.len(), 1);
        assert_eq!(presets.unsaved_count(), 1);
        assert!(listed(&presets)[0].unsaved);
        let all = presets.save_all_review();
        assert_eq!(all, [review]);
    }

    #[test]
    fn the_save_reviews_come_as_lines() {
        let dir = Dir::new("listing-save-lines");
        let saved = Saved {
            presets: vec![Preset::from_text("desk", "Desk", "allow id 046d:c31c\n")],
            damaged: Vec::new(),
        };
        let mut presets = Presets::open_with(Some(dir.presets()), Some(saved), Some(dir.state()));
        presets
            .set_rules("desk", "allow id 046d:c31c\nblock id 1234:5678\n")
            .unwrap();
        let say = |message: &crate::text::Message| crate::text::Text::english().show(message).text;
        let lines = presets.save_review("desk").expect("a draft").lines();
        assert!(say(&lines.intro).starts_with("The saved copy changes as below"));
        assert_eq!(lines.changes.len(), 1, "only the list with rules");
        assert_eq!(say(&lines.changes[0].heading), "1 rule added");
        let all = presets.save_all_lines();
        assert_eq!(
            say(&all.intro),
            "This preset is saved with one password prompt. Check that the prompt counts the same."
        );
        assert_eq!(all.presets.len(), 1);
        assert!(
            say(&all.presets[0]).contains("Desk"),
            "{:?}",
            say(&all.presets[0])
        );
        // a preset never saved is kept as new, whatever its diff holds
        let id = presets.create("Fresh", "allow id 1:2\n").unwrap();
        let new = presets.save_review(&id).expect("a draft");
        assert!(say(&new.lines().intro).starts_with("The preset is kept where only a password"));
    }
}

mod offer {
    use super::*;
    use crate::active::Status;
    use crate::protection::Protection;

    const READY: ApplyContext<'static> = ApplyContext {
        connected: true,
        protection: Some(Protection::Protected),
        busy: false,
        store_known: true,
        active_id: "",
        active_status: Status::Modified,
    };

    fn desk(dir: &Dir) -> (Presets, String) {
        let mut presets = dir.open();
        let id = presets.create("Desk", "allow id 046d:c31c\n").unwrap();
        (presets, id)
    }

    #[test]
    fn a_preset_can_be_applied_when_nothing_is_in_the_way() {
        let dir = Dir::new("offer-ready");
        let (presets, id) = desk(&dir);
        let offer = presets.apply_offer(&id, &READY);
        assert_eq!(
            offer,
            ApplyOffer {
                enabled: true,
                hint: None
            }
        );
        assert_eq!(
            presets.apply_offer("none", &READY),
            ApplyOffer {
                enabled: false,
                hint: None
            }
        );
    }

    #[test]
    fn the_facts_the_session_keeps_make_the_offer() {
        use crate::presets::ApplyFacts;
        let dir = Dir::new("offer-facts");
        let (presets, id) = desk(&dir);
        let facts = ApplyFacts {
            connected: true,
            protection: Some(Protection::Protected),
            busy: false,
            active_id: String::new(),
            active_status: Status::Modified,
        };
        assert!(facts.open());
        assert_eq!(facts.context(true), READY);
        assert_eq!(
            presets.apply_offer(&id, &facts.context(true)),
            ApplyOffer {
                enabled: true,
                hint: None
            }
        );
        // the saved presets not read yet
        assert_eq!(
            presets.apply_offer(&id, &facts.context(false)),
            ApplyOffer {
                enabled: false,
                hint: Some(ApplyHint::StoreNotRead)
            }
        );
        let paused = ApplyFacts {
            protection: Some(Protection::Paused),
            ..facts.clone()
        };
        assert!(!paused.open());
        assert_eq!(
            presets.apply_offer(&id, &paused.context(true)),
            ApplyOffer {
                enabled: false,
                hint: Some(ApplyHint::EndPausedFirst)
            }
        );
        // not connected, busy, or the preset already in effect: off with nothing to tell
        for facts in [
            ApplyFacts {
                connected: false,
                ..facts.clone()
            },
            ApplyFacts {
                busy: true,
                ..facts.clone()
            },
            ApplyFacts {
                active_id: id.clone(),
                active_status: Status::Active,
                ..facts
            },
        ] {
            assert_eq!(
                presets.apply_offer(&id, &facts.context(true)),
                ApplyOffer {
                    enabled: false,
                    hint: None
                }
            );
        }
        // before the session has heard anything: not connected, and nothing is paused
        let unknown = ApplyFacts::default();
        assert!(!unknown.open());
        assert_eq!(presets.apply_offer(&id, &unknown.context(true)).hint, None);
    }

    #[test]
    fn what_is_in_the_way_is_said_in_order() {
        let dir = Dir::new("offer-blocked");
        let (presets, id) = desk(&dir);
        let paused = ApplyContext {
            protection: Some(Protection::Paused),
            ..READY
        };
        assert_eq!(
            presets.apply_offer(&id, &paused),
            ApplyOffer {
                enabled: false,
                hint: Some(ApplyHint::EndPausedFirst)
            }
        );
        let unknown = ApplyContext {
            store_known: false,
            ..READY
        };
        assert_eq!(
            presets.apply_offer(&id, &unknown),
            ApplyOffer {
                enabled: false,
                hint: Some(ApplyHint::StoreNotRead)
            }
        );
        // not connected or busy: off, with nothing to tell
        for context in [
            ApplyContext {
                connected: false,
                ..READY
            },
            ApplyContext {
                busy: true,
                ..READY
            },
        ] {
            assert_eq!(
                presets.apply_offer(&id, &context),
                ApplyOffer {
                    enabled: false,
                    hint: None
                }
            );
        }
        // the preset in effect is not applied again
        let applied = ApplyContext {
            active_id: &id,
            active_status: Status::Active,
            ..READY
        };
        assert!(!presets.apply_offer(&id, &applied).enabled);
        let modified = ApplyContext {
            active_id: &id,
            active_status: Status::Modified,
            ..READY
        };
        assert!(presets.apply_offer(&id, &modified).enabled);
    }

    #[test]
    fn with_a_store_only_a_saved_preset_is_applied_and_a_draft_applies_its_saved_copy() {
        let dir = Dir::new("offer-store");
        let saved = Saved {
            presets: vec![Preset::from_text("desk", "Desk", "allow id 046d:c31c\n")],
            damaged: Vec::new(),
        };
        let mut presets = Presets::open_with(Some(dir.presets()), Some(saved), Some(dir.state()));
        assert_eq!(
            presets.apply_offer("desk", &READY),
            ApplyOffer {
                enabled: true,
                hint: None
            }
        );
        presets.set_rules("desk", "block id 1234:5678\n").unwrap();
        assert_eq!(
            presets.apply_offer("desk", &READY),
            ApplyOffer {
                enabled: true,
                hint: Some(ApplyHint::AppliesSaved)
            }
        );
        let id = presets.create("Office", "allow id 046d:c31c\n").unwrap();
        assert_eq!(
            presets.apply_offer(&id, &READY),
            ApplyOffer {
                enabled: false,
                hint: Some(ApplyHint::SaveFirst)
            }
        );
    }

    #[test]
    fn a_preset_with_lines_nobody_reads_is_not_applied() {
        let dir = Dir::new("offer-unparsed");
        let mut presets = dir.open();
        let id = presets
            .create("Odd", "allow id 046d:c31c\nfuture-clause nonsense here\n")
            .unwrap();
        let offer = presets.apply_offer(&id, &READY);
        assert!(!offer.enabled);
        assert_eq!(offer.hint, Some(ApplyHint::NotUnderstood));
    }
}
