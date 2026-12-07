//! The active preset against the live rules: the live rules saved as a preset, which becomes the active one once
//! the Helper's store has it, and, after a rule is deleted on the Rules page, the Modified notice with Save
//! into preset, which stays until that draft is saved too.

use std::sync::Arc;

use usbguard_gui_core::active::Status;
use usbguard_gui_core::text::Message;
use usbguard_gui_session::fake::FakeStore;
use usbguard_gui_session::{
    Answer, Event, ModifiedNotice, PresetAction, PresetsEvent, Rules, StoreState,
};

use crate::common::{Frontend, Home, bus};

const KEYBOARD: &str = "allow id 046d:c31c";
const STICK: &str = "allow id 0781:5567";

/// Waits for Save into preset (`into`) or the live rules saved as a preset to end.
fn active_saved(app: &mut Frontend, into: bool) -> Answer {
    app.until("the save to end", |event| match event {
        Event::Presets(PresetsEvent::ActiveSaved {
            into: saved,
            answer,
        }) if *saved == into => Some(answer.clone()),
        _ => None,
    })
}

#[test]
fn the_live_rules_are_saved_as_a_preset_and_a_change_of_them_into_it() {
    let bus = bus(true, &[KEYBOARD, STICK]);
    let store = Arc::new(FakeStore::with(&[(
        "saved-stick",
        "Stick only",
        &format!("{STICK}\n"),
    )]));
    let home = Home::new();
    let mut app = Frontend::start(&home, &bus, Arc::clone(&store));
    // only the Helper keeps an active preset
    app.helper_known();
    // there are presets and the live rules are none of them: the page offers to save them as one
    let view = app.library("the offer to save the live rules", |view| {
        view.store == StoreState::Known && view.offer_save
    });
    assert_eq!(view.modified, None);

    app.ui.mark();
    app.ui.session().save_live_as("Live".to_owned());
    let answer = active_saved(&mut app, false);
    assert_eq!(
        answer,
        Answer::done(Some(Message::PresetSavedAsActive {
            preset: "Live".to_owned()
        }))
    );
    // with the Helper's store it is a draft until it is saved, and the active preset once it is
    let view = app.library("the draft", |view| {
        view.rows.iter().any(|row| row.name == "Live")
    });
    let draft = view
        .rows
        .iter()
        .find(|row| row.name == "Live")
        .map(|row| row.id.clone())
        .expect("the preset of the live rules");
    assert!(view.presets.unsaved(&draft));
    app.ui.mark();
    app.ui.session().save_preset(draft);
    let (live, answer) = app.done(PresetAction::Save);
    assert!(answer.is_done(), "{answer:?}");
    app.until("the preset active", |event| match event {
        Event::Presets(PresetsEvent::Active(view))
            if view.id.as_deref() == Some(live.as_str()) && view.status == Status::Active =>
        {
            Some(())
        }
        _ => None,
    });
    let view = app.library("the active preset in its row", |view| {
        view.row(&live).is_some_and(|row| row.active)
    });
    assert!(!view.offer_save, "the live rules are a preset's now");
    assert_eq!(view.modified, None);

    // the stick's rule is deleted on the Rules page: the live rules are no longer the active preset's
    app.ui.mark();
    app.ui.session().refresh_rules();
    let rule = app.until("the stick's rule listed", |event| match event {
        Event::Rules(Rules::Listed { rows, .. }) => rows
            .iter()
            .find(|row| row.raw.contains("0781:5567"))
            .map(|row| row.id),
        _ => None,
    });
    app.ui.mark();
    app.ui.session().remove_rule(rule, false);
    let outcome = app.until("the removal to end", |event| match event {
        Event::RuleRemoved { outcome, .. } => Some(outcome.key()),
        _ => None,
    });
    assert_eq!(outcome, "done");
    let view = app.library("the Modified notice", |view| view.modified.is_some());
    assert_eq!(
        view.modified,
        Some(ModifiedNotice {
            id: live.clone(),
            name: "Live".to_owned(),
            can_save_into: true,
        })
    );
    assert!(view.row(&live).is_some_and(|row| row.modified));

    // Save into preset: the preset takes the live rules as a draft, which the Helper's store has once it is
    // saved, and then the notice goes
    app.ui.mark();
    app.ui.session().save_into_preset();
    let answer = active_saved(&mut app, true);
    assert_eq!(
        answer,
        Answer::done(Some(Message::PresetSavedInto {
            preset: "Live".to_owned()
        }))
    );
    let view = app.library("the draft of the active preset", |view| {
        view.presets.unsaved(&live)
    });
    assert_eq!(view.rules(&live).map(|rules| rules.rows.len()), Some(1));
    assert!(view.modified.is_some(), "the saved one is still the old");
    app.ui.mark();
    app.ui.session().save_preset(live.clone());
    let (_, answer) = app.done(PresetAction::Save);
    assert!(answer.is_done(), "{answer:?}");
    let view = app.library("the notice gone", |view| view.modified.is_none());
    assert!(
        view.row(&live)
            .is_some_and(|row| row.active && !row.modified)
    );
    assert_eq!(app.live_rules(), [KEYBOARD]);
}
