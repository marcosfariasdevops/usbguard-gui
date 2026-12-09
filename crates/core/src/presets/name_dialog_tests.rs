use std::fs;

use super::*;
use crate::text::Text;

fn said(message: &Message) -> String {
    Text::english().show(message).text
}

/// A presets directory of its own, with one preset named "Home" in it.
fn with_home(name: &str) -> (Presets, String, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!(
        "usbguard-gui-name-dialog-{name}-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let mut presets = Presets::open(Some(dir.join("presets")));
    let id = presets.create("Home", "").unwrap();
    (presets, id, dir)
}

#[test]
fn each_mode_has_its_title_and_button() {
    for (mode, title, button) in [
        (NameMode::New, "New preset", "Create"),
        (
            NameMode::Generate,
            "Preset from connected devices",
            "Generate",
        ),
        (NameMode::Rename, "Rename preset", "Rename"),
        (NameMode::Duplicate, "Duplicate preset", "Duplicate"),
        (NameMode::SaveLive, "Save as preset", "Save"),
    ] {
        let dialog = NameDialog::of(mode, "home", "Home");
        assert_eq!(said(&dialog.title), title, "{mode:?}");
        assert_eq!(said(&dialog.button), button, "{mode:?}");
    }
}

#[test]
fn each_mode_starts_the_field_with_its_own_name() {
    let first = |mode| NameDialog::of(mode, "home", "Home").default_name;
    assert_eq!(first(NameMode::New), "");
    assert_eq!(first(NameMode::Rename), "Home");
    assert_eq!(first(NameMode::Generate), "Connected devices");
    assert_eq!(first(NameMode::SaveLive), "Current rules");
    assert!(first(NameMode::Duplicate).contains("Home"));
    assert_ne!(first(NameMode::Duplicate), "Home");
}

#[test]
fn only_new_takes_rules_and_only_generate_explains() {
    for mode in [
        NameMode::New,
        NameMode::Generate,
        NameMode::Rename,
        NameMode::Duplicate,
        NameMode::SaveLive,
    ] {
        let dialog = NameDialog::of(mode, "", "");
        assert_eq!(dialog.takes_rules, mode == NameMode::New, "{mode:?}");
        assert_eq!(
            dialog.explained.is_some(),
            mode == NameMode::Generate,
            "{mode:?}"
        );
    }
}

#[test]
fn a_rename_may_keep_the_name_but_a_copy_may_not() {
    let (presets, id, dir) = with_home("except");
    let rename = NameDialog::of(NameMode::Rename, &id, "Home");
    assert!(rename.check(Some(&presets), "Home").usable);
    assert!(rename.check(Some(&presets), "  home ").usable);
    assert!(NameDialog::check_for(NameMode::Rename, &id, Some(&presets), "Home").usable);
    assert!(!NameDialog::check_for(NameMode::Duplicate, &id, Some(&presets), "Home").usable);
    let copy = NameDialog::of(NameMode::Duplicate, &id, "Home");
    let check = copy.check(Some(&presets), "Home");
    assert!(!check.usable);
    assert!(check.problem.is_some());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_blank_name_is_refused_without_a_word_and_a_name_with_blanks_around_it_is_not() {
    let (presets, _, dir) = with_home("blank");
    let dialog = NameDialog::of(NameMode::New, "", "");
    let blank = dialog.check(Some(&presets), "   ");
    assert!(!blank.usable);
    assert_eq!(blank.problem, None);
    assert!(dialog.check(Some(&presets), "  Travel ").usable);
    assert_eq!(NameDialog::trimmed("  Travel "), "Travel");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn with_no_presets_read_nothing_can_be_saved() {
    let dialog = NameDialog::of(NameMode::New, "", "");
    assert_eq!(
        dialog.check(None, "Travel"),
        NameCheck {
            usable: false,
            problem: None
        }
    );
}
