//! What a view says of the presets against what the session knows beside them.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use usbguard_gui_core::active::Status;
use usbguard_gui_core::presets::{ApplyFacts, ApplyHint, ApplyOffer, Busy, Preset, Presets, Saved};
use usbguard_gui_core::protection::Protection;

use super::{ModifiedNotice, PresetsStanding, PresetsView};
use crate::StoreState;

/// Two presets the Helper keeps: Home, with a rule for one device, and Travel, which allows everything.
fn saved() -> Presets {
    let saved = Saved {
        presets: vec![
            Preset::from_text("home", "Home", "allow id 046d:c52b\n"),
            Preset::from_text("travel", "Travel", "allow\n"),
        ],
        damaged: vec![],
    };
    Presets::open_with(None, Some(saved), None)
}

/// Connected and Protected, with Home the active preset the live policy has moved away from.
fn modified() -> PresetsStanding {
    PresetsStanding {
        facts: ApplyFacts {
            connected: true,
            protection: Some(Protection::Protected),
            busy: false,
            active_id: "home".into(),
            active_status: Status::Modified,
        },
        active_name: "Home".into(),
        ..PresetsStanding::default()
    }
}

fn against(standing: &PresetsStanding) -> PresetsView {
    PresetsView::against(saved(), StoreState::Known, standing)
}

#[test]
fn with_nothing_known_of_the_window_nothing_is_offered() {
    let view = PresetsView::new(saved(), StoreState::Known);
    assert_eq!(view.rows.len(), 2);
    assert!(
        view.rows
            .iter()
            .all(|row| !row.active && !row.apply.enabled)
    );
    assert!(!view.connected && !view.can_generate && !view.can_apply);
    assert_ne!(view.busy, Some(Busy::Working));
    assert!(
        view.can_save,
        "the saved presets are known and nothing waits"
    );
    assert!(view.can_rename && view.can_delete && !view.editing);
    assert!(view.rows.iter().all(|row| row.can_export));
    assert_eq!(view.modified, None);
    assert!(!view.offer_save && !view.unprotected);
    assert_eq!(view.imported_broad, []);
}

#[test]
fn the_view_says_the_one_thing_the_page_waits_for() {
    assert_eq!(PresetsView::new(saved(), StoreState::Known).busy, None);
    assert_eq!(
        PresetsView::new(saved(), StoreState::Loading).busy,
        Some(Busy::ReadingSaved)
    );
    // a review or an apply under way is said before the saved presets being read
    let mut applying = modified();
    applying.facts.busy = true;
    assert_eq!(
        PresetsView::against(saved(), StoreState::Loading, &applying).busy,
        Some(Busy::Working)
    );
}

#[test]
fn the_rows_say_which_preset_is_active_modified_and_not_reviewed() {
    let standing = PresetsStanding {
        unreviewed: vec!["travel".into()],
        ..modified()
    };
    let view = against(&standing);
    let home = view.row("home").expect("Home");
    assert!(home.active && home.modified && !home.not_reviewed && !home.warns());
    assert!(home.apply.enabled, "Re-apply puts the preset back");
    let travel = view.row("travel").expect("Travel");
    assert!(!travel.active && travel.not_reviewed);
    assert!(travel.warns(), "not reviewed and it has a broad rule");
    assert!(travel.apply.enabled);
    assert_eq!(view.row("gone"), None);
}

#[test]
fn the_modified_notice_names_the_active_preset_and_says_what_it_offers() {
    let view = against(&modified());
    assert_eq!(
        view.modified,
        Some(ModifiedNotice {
            id: "home".into(),
            name: "Home".into(),
            can_save_into: true,
        })
    );
    assert!(view.can_apply && view.can_generate && view.connected);

    // while a review or an apply runs neither Save into preset nor Re-apply is asked
    let mut busy = modified();
    busy.facts.busy = true;
    let view = against(&busy);
    assert!(view.busy == Some(Busy::Working) && !view.can_apply);
    assert_eq!(
        view.modified.map(|notice| notice.can_save_into),
        Some(false)
    );

    // in effect: no notice
    let mut active = modified();
    active.facts.active_status = Status::Active;
    assert_eq!(against(&active).modified, None);
}

#[test]
fn while_paused_nothing_is_applied_and_each_row_says_why() {
    let mut paused = modified();
    paused.facts.protection = Some(Protection::Paused);
    let view = against(&paused);
    assert!(!view.can_apply);
    for row in &view.rows {
        assert_eq!(
            row.apply,
            ApplyOffer {
                enabled: false,
                hint: Some(ApplyHint::EndPausedFirst)
            }
        );
    }
    // Save into preset writes no rule to the daemon: it stays
    assert_eq!(view.modified.map(|notice| notice.can_save_into), Some(true));
}

#[test]
fn until_the_saved_presets_are_known_nothing_is_saved_or_applied() {
    for store in [StoreState::Loading, StoreState::Unreadable("denied".into())] {
        let view = PresetsView::against(saved(), store, &modified());
        assert!(!view.can_save);
        assert!(view.can_apply, "the window would let a preset be applied");
        assert_eq!(
            view.row("travel").map(|row| row.apply),
            Some(ApplyOffer {
                enabled: false,
                hint: Some(ApplyHint::StoreNotRead)
            })
        );
    }
}

#[test]
fn saving_the_live_rules_is_offered_only_beside_presets() {
    let unsaved = PresetsStanding {
        live_unsaved: true,
        ..PresetsStanding::default()
    };
    assert!(against(&unsaved).offer_save);
    assert!(!PresetsView::against(Presets::open(None), StoreState::Known, &unsaved).offer_save);
    assert!(!against(&PresetsStanding::default()).offer_save);
}

/// A presets directory of its own, removed at the end.
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "usbguard-gui-view-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn presets_no_store_keeps_are_said_to_be_unprotected() {
    assert!(
        !against(&PresetsStanding::default()).unprotected,
        "the Helper keeps them"
    );
    let dir = TempDir::new();
    let mut files = Presets::open(Some(dir.0.clone()));
    let empty = PresetsView::new(files.clone(), StoreState::Known);
    assert!(!empty.unprotected, "no preset to protect");
    files.create("Desk", "allow id 046d:c31c\n").unwrap();
    assert!(PresetsView::new(files, StoreState::Known).unprotected);
}

#[test]
fn a_preset_s_editor_offers_apply_when_it_is_the_modified_active_one() {
    let view = against(&modified());
    let home = view.rules("home").expect("Home");
    assert!(home.active && home.modified && home.can_apply);
    assert!(home.can_edit && !home.checking);
    let travel = view.rules("travel").expect("Travel");
    assert!(!travel.active && !travel.modified && travel.can_apply);
    assert_eq!(view.rules("gone"), None);

    let mut paused = modified();
    paused.facts.protection = Some(Protection::Paused);
    let view = against(&paused);
    assert!(
        view.rules("home")
            .is_some_and(|rules| rules.modified && !rules.can_apply)
    );

    // a line the parser does not understand: the preset is not applied
    let saved = Saved {
        presets: vec![Preset::from_text(
            "home",
            "Home",
            "allow id 046d:c52b\nnonsense here\n",
        )],
        damaged: vec![],
    };
    let unread = Presets::open_with(None, Some(saved), None);
    let view = PresetsView::against(unread, StoreState::Known, &modified());
    let rules = view.rules("home").expect("Home");
    assert_eq!(rules.unreadable, 1);
    assert!(!rules.can_apply);
}
