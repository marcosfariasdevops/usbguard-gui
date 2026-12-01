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
fn state_keeps_what_to_undo() {
    let state = State {
        hold: Some(Hold {
            inserted: "apply-policy".to_owned(),
            implicit: "block".to_owned(),
            paused_until: Some(1_800_000_000),
            screen_lock: false,
        }),
        ..State::default()
    };
    let text = toml::to_string(&state).unwrap();
    assert_eq!(parse::<State>(&text), Ok(state));
}

#[test]
fn the_directories_follow_xdg_then_home() {
    let dir = app_dir(Some("/x/config".into()), Some("/home/u".into()), ".config");
    assert_eq!(dir, Some(PathBuf::from("/x/config/usbguard-gui")));
    let relative = app_dir(
        Some("relative".into()),
        Some("/home/u".into()),
        ".local/state",
    );
    assert_eq!(
        relative,
        Some(PathBuf::from("/home/u/.local/state/usbguard-gui"))
    );
    assert_eq!(app_dir(None, None, ".config"), None);
}

#[test]
fn without_a_home_nothing_is_saved() {
    let mut file = File::<Settings>::open(None);
    assert!(matches!(
        file.save(Settings::default()),
        Err(Problem::Unwritable(_))
    ));
}
