//! The presets. With the Helper a preset made or edited here is a draft: Save shows its diff and
//! puts it in the Helper's store, Save All does it for every draft, Discard drops it. Without the
//! Helper there is no store, which is what the unprotected notice says.

use std::sync::Arc;

use usbguard_gui_core::editor::Edit;
use usbguard_gui_core::presets::{ApplyHint, ApplyOffer, presets_dir};
use usbguard_gui_core::rule::Target;
use usbguard_gui_core::text::Message;
use usbguard_gui_session::fake::FakeStore;
use usbguard_gui_session::{
    Asking, EditChange, EditRequest, Event, PresetAction, PresetsEvent, Problem, StoreState,
};

use crate::common::{Frontend, Home, bus};
use crate::questions::{asked, reply};

const KEYBOARD: &str = "allow id 046d:c31c";
const STICK: &str = "allow id 0781:5567";

fn saved_desk() -> Arc<FakeStore> {
    Arc::new(FakeStore::with(&[(
        "saved-desk",
        "Desk",
        &format!("{KEYBOARD}\n{STICK}\n"),
    )]))
}

#[test]
fn an_apply_refused_for_a_lock_out_is_reviewed_again_by_the_session() {
    // the keyboard is the only input device, and the preset allows only a flash drive
    let bus = bus(true, &[KEYBOARD]);
    bus.bus().other_inputs = 0;
    let store = Arc::new(FakeStore::with(&[(
        "saved-stick",
        "Stick only",
        &format!("{STICK}\n"),
    )]));
    let home = Home::new();
    let mut app = Frontend::start(&home, &bus, store);
    app.library("the saved preset, with Apply", |view| {
        view.row("saved-stick").is_some_and(|row| row.apply.enabled)
    });

    // the frontend sends the apply the user chose, and no review after its answer
    app.ui.mark();
    app.ui.session().apply_preset("saved-stick".to_owned());
    app.until("the apply refused", |event| match event {
        Event::Presets(PresetsEvent::Applied { answer, .. }) => {
            assert_eq!(answer.problem, Some(Problem::Lockout));
            Some(())
        }
        _ => None,
    });
    let review = app.until("the review that follows by itself", |event| match event {
        Event::Presets(PresetsEvent::Reviewed {
            id,
            review: Some(review),
            ..
        }) if id == "saved-stick" => Some(review.clone()),
        _ => None,
    });
    let names = review.lockout.clone().unwrap_or_default();
    assert_eq!(names.len(), 1, "the keyboard would stop working: {names:?}");
    // Apply's question follows the review, finished: it says Apply anyway, and the session holds the apply
    let (serial, question) = asked(&mut app, Asking::Apply);
    assert_eq!(
        question,
        Message::apply_question("Stick only".to_owned(), review.prompts, true)
    );
    assert_eq!(
        Message::apply_warning(review.lockout.as_deref()),
        Some(Message::LockoutApply { names })
    );
    assert_eq!(app.live_rules(), [KEYBOARD], "nothing was written");

    // the user confirms: the session applies it, confirmed
    reply(&mut app, Asking::Apply, serial, true);
    let applied = app.until("the apply", |event| match event {
        Event::Presets(PresetsEvent::Applied { answer, .. }) => Some(answer.clone()),
        _ => None,
    });
    assert!(applied.is_done(), "{applied:?}");
}

#[test]
fn opening_an_editor_has_the_preset_files_read_again() {
    let bus = bus(false, &[KEYBOARD]);
    let home = Home::new();
    let mut app = Frontend::start(&home, &bus, Arc::new(FakeStore::default()));
    app.library("the presets", |view| view.store == StoreState::Known);
    app.ui.mark();
    app.ui
        .session()
        .create_preset("Desk".to_owned(), format!("{KEYBOARD}\n"));
    let (id, _) = app.done(PresetAction::Create);
    let view = app.library("the preset", |view| view.presets.get(&id).is_some());
    assert_eq!(view.rules(&id).map(|rules| rules.rows.len()), Some(1));

    // its file changes outside the app; the frontend only says an editor opened
    let dir = presets_dir(&home.dirs()).expect("a directory for the presets");
    let file = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .find(|path| path.is_file())
        .expect("the preset's file");
    let text = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, text.replace("046d:c31c", "0781:5567")).unwrap();
    app.ui.mark();
    app.ui.session().preset_editor_opened();
    app.library("the preset read again", |view| {
        view.rules(&id)
            .is_some_and(|rules| rules.rows.iter().any(|row| row.0.raw == STICK))
    });
}

#[test]
fn a_draft_is_reviewed_and_saved_through_the_helper() {
    let bus = bus(true, &[KEYBOARD]);
    let store = saved_desk();
    let home = Home::new();
    let mut app = Frontend::start(&home, &bus, Arc::clone(&store));
    // what the Presets page offers comes with the view: once connected, Apply works for a saved preset
    let view = app.library("the saved presets, with Apply", |view| {
        view.store == StoreState::Known
            && view.row("saved-desk").is_some_and(|row| row.apply.enabled)
    });
    assert!(view.presets.has_store(), "with the Helper there is a store");
    assert!(!view.unprotected, "so the presets are protected");
    assert!(!view.presets.unsaved("saved-desk"));
    assert!(view.can_apply && view.can_save);
    assert_eq!(
        view.row("saved-desk").map(|row| row.apply),
        Some(ApplyOffer {
            enabled: true,
            hint: None
        })
    );

    // a new preset is a draft: every rule of it is in the diff
    app.ui.mark();
    app.ui.session().create_preset(
        "Office".to_owned(),
        "allow id 1234:5678\nblock id 8765:4321\n".to_owned(),
    );
    let (office, answer) = app.done(PresetAction::Create);
    assert!(answer.is_done(), "{answer:?}");
    let view = app.library("the draft", |view| view.presets.get(&office).is_some());
    assert!(view.presets.unsaved(&office) && !view.presets.is_saved(&office));
    // a draft never saved has nothing to go back to: its row offers no Discard
    assert!(view.row(&office).is_some_and(|row| !row.can_discard));
    let diff = view.presets.save_diff(&office).expect("a draft has a diff");
    assert_eq!(
        (diff.added.len(), diff.removed.len(), diff.moved.len()),
        (2, 0, 0)
    );
    // with the store only a saved preset is applied: this one says to save it first
    assert_eq!(
        view.row(&office).map(|row| row.apply),
        Some(ApplyOffer {
            enabled: false,
            hint: Some(ApplyHint::SaveFirst)
        })
    );

    // saving puts it in the store, after which there is nothing to save
    app.ui.mark();
    app.ui.session().save_preset(office.clone());
    let (saved, answer) = app.done(PresetAction::Save);
    assert_eq!(
        answer.message,
        Some(Message::PresetSaved {
            preset: "Office".to_owned()
        })
    );
    assert_eq!(store.names().len(), 2, "{:?}", store.names());
    let view = app.library("the saved draft", |view| view.presets.is_saved(&saved));
    assert!(!view.presets.unsaved(&saved));
    assert_eq!(view.presets.save_diff(&saved), None);
    assert!(view.row(&saved).is_some_and(|row| row.apply.enabled));
}

#[test]
fn an_edit_of_a_saved_preset_is_a_draft_that_is_saved_or_discarded() {
    let bus = bus(true, &[KEYBOARD]);
    let store = saved_desk();
    let home = Home::new();
    let mut app = Frontend::start(&home, &bus, Arc::clone(&store));
    app.library("the saved preset", |view| {
        view.presets.is_saved("saved-desk")
    });

    let add = |app: &mut Frontend, rule: &str| {
        let request = EditRequest::new(
            "saved-desk".to_owned(),
            EditChange::Add(rule.to_owned()),
            String::new(),
            String::new(),
        );
        let tag = request.tag;
        app.ui.mark();
        app.ui.session().edit_preset(request);
        app.until("the edit's end", |event| match event {
            Event::Presets(PresetsEvent::Edited {
                tag: done, answer, ..
            }) if *done == tag => Some(answer.problem),
            _ => None,
        })
    };
    assert_eq!(add(&mut app, "block id 1234:5678"), None);
    let view = app.latest_library();
    assert!(view.presets.is_saved("saved-desk") && view.presets.unsaved("saved-desk"));
    // its row offers Discard: there is a saved copy to go back to
    assert!(view.row("saved-desk").is_some_and(|row| row.can_discard));
    let diff = view
        .presets
        .save_diff("saved-desk")
        .expect("the edit is a draft");
    assert_eq!((diff.added.len(), diff.removed.len()), (1, 0));
    assert_eq!(view.rules("saved-desk").unwrap().rows.len(), 3);

    // discarding goes back to what was saved
    app.ui.mark();
    app.ui.session().discard_preset("saved-desk".to_owned());
    let (_, answer) = app.done(PresetAction::Discard);
    assert!(answer.is_done(), "{answer:?}");
    let view = app.library("the draft dropped", |view| {
        !view.presets.unsaved("saved-desk")
    });
    assert!(view.row("saved-desk").is_some_and(|row| !row.can_discard));
    assert_eq!(view.rules("saved-desk").unwrap().rows.len(), 2);

    // an edit saved goes into the store with the Helper
    assert_eq!(add(&mut app, "block id 1234:5678"), None);
    app.ui.mark();
    app.ui.session().save_preset("saved-desk".to_owned());
    let (_, answer) = app.done(PresetAction::Save);
    assert!(answer.is_done(), "{answer:?}");
    let view = app.library("the edit saved", |view| !view.presets.unsaved("saved-desk"));
    assert_eq!(view.rules("saved-desk").unwrap().rows.len(), 3);
}

#[test]
fn save_all_saves_every_draft_and_a_draft_never_saved_can_be_discarded() {
    let bus = bus(true, &[KEYBOARD]);
    let store = Arc::new(FakeStore::with(&[]));
    let home = Home::new();
    let mut app = Frontend::start(&home, &bus, Arc::clone(&store));
    app.library("the store read", |view| view.store == StoreState::Known);

    let mut drafts = Vec::new();
    for name in ["Home", "Travel", "Lab"] {
        app.ui.mark();
        app.ui
            .session()
            .create_preset(name.to_owned(), format!("{KEYBOARD}\n"));
        drafts.push(app.done(PresetAction::Create).0);
    }
    let view = app.library("three drafts", |view| {
        drafts.iter().all(|id| view.presets.unsaved(id))
    });
    assert!(drafts.iter().all(|id| view.presets.save_diff(id).is_some()));
    // what the page lists and what Save All reviews, worked out by the shared code
    assert_eq!(view.presets.unsaved_count(), 3);
    assert_eq!(view.rows.len(), 3);
    assert_eq!(view.presets.save_all_review().len(), 3);
    assert_eq!(
        view.presets
            .row_of(&drafts[1])
            .map(|at| view.rows[at].name.clone()),
        Some("Travel".to_owned())
    );

    // one of them is not wanted
    app.ui.mark();
    app.ui.session().discard_preset(drafts[2].clone());
    app.done(PresetAction::Discard);
    app.library("the draft gone", |view| {
        view.presets.get(&drafts[2]).is_none()
    });

    app.ui.mark();
    app.ui.session().save_all_presets();
    let (_, answer) = app.done(PresetAction::SaveAll);
    assert!(answer.is_done(), "{answer:?}");
    let mut names = store.names();
    names.sort();
    assert_eq!(names, ["Home", "Travel"]);
    let view = app.library("nothing left to save", |view| {
        view.presets
            .presets()
            .iter()
            .all(|preset| !view.presets.unsaved(preset.id()))
    });
    assert_eq!(view.presets.presets().len(), 2);
    assert_eq!(view.presets.unsaved_count(), 0);
    assert_eq!(view.presets.save_all_review(), []);
}

#[test]
fn without_the_helper_there_is_no_store_and_the_presets_are_files() {
    let bus = bus(false, &[KEYBOARD]);
    let home = Home::new();
    let mut app = Frontend::start(&home, &bus, Arc::new(FakeStore::default()));
    let view = app.library("the presets known", |view| view.store == StoreState::Known);
    assert!(!view.presets.has_store());
    assert!(!view.unprotected, "no preset yet to say it of");

    app.ui.mark();
    app.ui
        .session()
        .create_preset("Desk".to_owned(), format!("{KEYBOARD}\n"));
    let (id, answer) = app.done(PresetAction::Create);
    assert!(answer.is_done(), "{answer:?}");
    let view = app.library("the preset", |view| view.presets.get(&id).is_some());
    assert!(
        !view.presets.is_saved(&id),
        "nothing is saved without a store"
    );
    // the session says when the unprotected notice shows
    assert!(!view.presets.has_store());
    assert!(view.unprotected);

    // and it can still be edited
    let request = EditRequest::new(
        id.clone(),
        EditChange::Rule(Edit::SetTarget {
            at: 0,
            target: Target::Reject,
        }),
        KEYBOARD.to_owned(),
        String::new(),
    );
    let tag = request.tag;
    app.ui.mark();
    app.ui.session().edit_preset(request);
    app.until("the edit's end", |event| match event {
        Event::Presets(PresetsEvent::Edited {
            tag: done, answer, ..
        }) if *done == tag => Some(answer.problem),
        _ => None,
    });
    assert_eq!(
        app.latest_library().rules(&id).unwrap().rows[0].0.target,
        Some(Target::Reject)
    );
}
