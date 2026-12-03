use std::path::PathBuf;

use super::*;

/// A directory of its own under the system's temporary directory, removed when dropped.
struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("usbguard-gui-store-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn file(&self) -> PathBuf {
        self.0.join("nested").join(SETTINGS_FILE)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_missing_file_gives_the_defaults_and_is_written_on_the_first_save() {
    let dir = Dir::new("missing");
    let mut file = File::<Settings>::open(Some(dir.file()));
    assert!(!file.existed());
    assert_eq!(file.problem(), None);
    assert!(
        file.value().autostart && file.value().start_minimized && !file.value().lock_on_screen_lock
    );
    let changed = Settings {
        autostart: false,
        ..file.value().clone()
    };
    file.save(changed.clone()).unwrap();
    let again = File::<Settings>::open(Some(dir.file()));
    assert!(again.existed());
    assert_eq!(again.value(), &changed);
}

#[test]
fn the_file_carries_its_version() {
    let dir = Dir::new("version");
    let mut file = File::<Settings>::open(Some(dir.file()));
    file.save(Settings::default()).unwrap();
    let text = fs::read_to_string(dir.file()).unwrap();
    assert!(text.contains("version = 1"), "{text}");
    assert!(text.contains("start-minimized = true"), "{text}");
}

#[test]
fn a_corrupt_file_is_reported_and_left_untouched() {
    let dir = Dir::new("corrupt");
    fs::create_dir_all(dir.file().parent().unwrap()).unwrap();
    fs::write(dir.file(), "version = 1\nautostart = maybe\n").unwrap();
    let mut file = File::<Settings>::open(Some(dir.file()));
    assert!(matches!(file.problem(), Some(Problem::Unreadable(_))));
    assert_eq!(file.value(), &Settings::default());
    let changed = Settings {
        autostart: false,
        ..Settings::default()
    };
    assert!(file.save(changed.clone()).is_err());
    // this run sees the change, the file does not
    assert_eq!(file.value(), &changed);
    assert_eq!(
        fs::read_to_string(dir.file()).unwrap(),
        "version = 1\nautostart = maybe\n"
    );
}

#[test]
fn a_newer_file_is_reported_and_left_untouched() {
    let dir = Dir::new("newer");
    fs::create_dir_all(dir.file().parent().unwrap()).unwrap();
    fs::write(dir.file(), "version = 7\nautostart = false\n").unwrap();
    let mut file = File::<Settings>::open(Some(dir.file()));
    assert_eq!(file.problem(), Some(&Problem::Newer(7)));
    assert!(file.save(Settings::default()).is_err());
    assert_eq!(
        fs::read_to_string(dir.file()).unwrap(),
        "version = 7\nautostart = false\n"
    );
}

#[test]
fn a_file_without_a_version_is_not_ours() {
    assert!(matches!(
        parse::<Settings>("autostart = true\n"),
        Err(Problem::Unreadable(_))
    ));
}

#[test]
fn keys_left_out_take_their_defaults() {
    let settings: Settings = parse("version = 1\nautostart = false\n").unwrap();
    assert!(!settings.autostart);
    assert!(settings.start_minimized);
}

#[test]
fn state_keeps_what_is_one_users() {
    let state = State {
        applying_preset: Some("travel".to_owned()),
        unreviewed_presets: vec!["home".to_owned()],
        saved_drafts: vec!["work".to_owned()],
        ..State::default()
    };
    let text = toml::to_string(&state).unwrap();
    assert_eq!(parse::<State>(&text), Ok(state));
}

#[test]
fn the_directories_follow_xdg_then_home() {
    let dir = app_dir(
        Some("/x/config".into()),
        Some("/home/u".into()),
        ".config",
        "usbguard-gui",
    );
    assert_eq!(dir, Some(PathBuf::from("/x/config/usbguard-gui")));
    let relative = app_dir(
        Some("relative".into()),
        Some("/home/u".into()),
        ".local/state",
        "usbguard-gui",
    );
    assert_eq!(
        relative,
        Some(PathBuf::from("/home/u/.local/state/usbguard-gui"))
    );
    assert_eq!(app_dir(None, None, ".config", "usbguard-gui"), None);
}

#[test]
fn each_frontend_names_its_own_directories() {
    let dirs = Dirs::under(
        [Some("/x/config".into()), None, Some("rel".into())],
        Some("/home/u".into()),
        "usbguard-gui-kde",
    );
    assert_eq!(
        dirs.settings(),
        Some(PathBuf::from("/x/config/usbguard-gui-kde/settings.toml"))
    );
    assert_eq!(
        dirs.ports(),
        Some(PathBuf::from("/x/config/usbguard-gui-kde/ports.toml"))
    );
    assert_eq!(
        dirs.state(),
        Some(PathBuf::from(
            "/home/u/.local/state/usbguard-gui-kde/state.toml"
        ))
    );
    assert_eq!(
        dirs.data,
        Some(PathBuf::from("/home/u/.local/share/usbguard-gui-kde"))
    );
    let homeless = Dirs::under([None, None, None], None, "usbguard-gui-kde");
    assert_eq!(homeless, Dirs::default());
    assert_eq!(homeless.settings(), None);
}

#[test]
fn without_a_home_nothing_is_saved() {
    let mut file = File::<Settings>::open(None);
    assert!(matches!(
        file.save(Settings::default()),
        Err(Problem::Unwritable(_))
    ));
}

#[test]
fn a_state_file_with_a_hold_and_an_active_preset_still_reads_and_drops_them() {
    let old = "version = 1\nactive-preset = \"home-dock\"\napplying-preset = \"travel\"\n\n[hold]\nbaseline-inserted = \"apply-policy\"\nbaseline-implicit = \"block\"\npaused-until = 1800000000\n";
    let state: State = parse(old).unwrap();
    assert_eq!(state.applying_preset.as_deref(), Some("travel"));
    let text = toml::to_string(&state).unwrap();
    assert!(text.contains("version = 1"), "{text}");
    assert!(!text.contains("active-preset"), "{text}");
    assert!(!text.contains("hold"), "{text}");
    assert!(!text.contains("paused-until"), "{text}");
}

#[test]
fn a_moved_preset_takes_its_unfinished_apply_and_its_mark_along() {
    let mut state = State {
        applying_preset: Some("draft".to_owned()),
        unreviewed_presets: vec!["draft".to_owned(), "other".to_owned()],
        ..State::default()
    };
    state.moved("draft", "saved");
    assert_eq!(state.applying_preset.as_deref(), Some("saved"));
    assert_eq!(state.unreviewed_presets, ["saved", "other"]);
}

#[test]
fn two_holders_of_the_state_file_keep_each_others_changes() {
    let dir = Dir::new("update");
    let path = dir.0.join(STATE_FILE);
    let mut presets = File::<State>::open(Some(path.clone()));
    let mut active = File::<State>::open(Some(path.clone()));
    active
        .update(|s| s.applying_preset = Some("travel".to_owned()))
        .unwrap();
    presets.update(|s| s.mark_unreviewed("home")).unwrap();
    active.update(|_| {}).unwrap();
    let read = File::<State>::open(Some(path));
    assert_eq!(read.value().applying_preset.as_deref(), Some("travel"));
    assert_eq!(read.value().unreviewed_presets, ["home"]);
    assert_eq!(active.value(), read.value());
}

#[test]
fn an_update_leaves_a_file_that_became_unreadable_alone() {
    let dir = Dir::new("update-corrupt");
    let path = dir.0.join(STATE_FILE);
    let mut file = File::<State>::open(Some(path.clone()));
    file.update(|_| {}).unwrap();
    fs::write(&path, "not toml [").unwrap();
    assert!(matches!(
        file.update(|s| s.applying_preset = Some("x".to_owned())),
        Err(Problem::Unreadable(_))
    ));
    assert_eq!(fs::read_to_string(&path).unwrap(), "not toml [");
}

#[test]
fn saving_through_a_symlink_keeps_the_link_and_updates_its_target() {
    let dir = Dir::new("symlink");
    let real = dir.0.join("real.toml");
    fs::write(&real, "version = 1\nautostart = true\n").unwrap();
    let link = dir.0.join(SETTINGS_FILE);
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let mut file = File::<Settings>::open(Some(link.clone()));
    file.save(Settings {
        autostart: false,
        ..Settings::default()
    })
    .unwrap();
    assert!(
        fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert!(
        fs::read_to_string(&real)
            .unwrap()
            .contains("autostart = false")
    );
}

#[test]
fn a_failed_write_leaves_no_temp_file_and_the_old_file() {
    let dir = Dir::new("failed");
    let target = dir.0.join(SETTINGS_FILE);
    // A directory cannot be replaced by a file: the rename fails.
    fs::create_dir_all(target.join("keep")).unwrap();
    assert!(write_atomically(&target, "version = 1\n").is_err());
    assert!(target.join("keep").is_dir());
    let leftovers: Vec<_> = fs::read_dir(&dir.0)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(leftovers, [OsString::from(SETTINGS_FILE)]);
}

#[test]
fn two_threads_saving_the_same_file_leave_valid_toml() {
    let dir = Dir::new("threads");
    let path = dir.file();
    let threads: Vec<_> = (0..2)
        .map(|n| {
            let path = path.clone();
            std::thread::spawn(move || {
                for i in 0..50 {
                    let mut file = File::<Settings>::open(Some(path.clone()));
                    file.save(Settings {
                        autostart: (n + i) % 2 == 0,
                        ..Settings::default()
                    })
                    .unwrap();
                }
            })
        })
        .collect();
    for thread in threads {
        thread.join().unwrap();
    }
    let file = File::<Settings>::open(Some(path));
    assert_eq!(file.problem(), None);
}

#[test]
fn a_version_below_one_is_unreadable_and_left_untouched() {
    for version in ["0", "-1"] {
        let dir = Dir::new(&format!("version{}", version.replace('-', "minus")));
        let path = dir.file();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let text = format!("version = {version}\nautostart = false\n");
        fs::write(&path, &text).unwrap();
        let mut file = File::<Settings>::open(Some(path.clone()));
        assert!(matches!(file.problem(), Some(Problem::Unreadable(_))));
        assert!(file.save(Settings::default()).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
    }
}

#[test]
fn saving_through_a_dangling_symlink_keeps_the_link_and_creates_its_target() {
    let dir = Dir::new("dangling");
    let link = dir.0.join(SETTINGS_FILE);
    std::os::unix::fs::symlink("real.toml", &link).unwrap();
    let mut file = File::<Settings>::open(Some(link.clone()));
    file.save(Settings::default()).unwrap();
    assert!(
        fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert!(
        fs::read_to_string(dir.0.join("real.toml"))
            .unwrap()
            .contains("version = 1")
    );
}

#[test]
fn a_save_keeps_the_mode_of_the_file_and_makes_new_ones_private() {
    use std::os::unix::fs::PermissionsExt;
    let dir = Dir::new("mode");
    let path = dir.0.join(SETTINGS_FILE);
    write_atomically(&path, "version = 1\n").unwrap();
    let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&path), 0o600);
    fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();
    write_atomically(&path, "version = 1\n").unwrap();
    assert_eq!(mode(&path), 0o640);
}
