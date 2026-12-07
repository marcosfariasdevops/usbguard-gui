//! The library of presets beside Draft and Save: a preset made from the connected devices, copied, renamed,
//! exported and deleted, a saved one renamed and deleted through the Helper, a file imported, reviewed and
//! applied, the preset files read again after another copy of the app changed them, and the Helper's store
//! read again after it could not be read.

use std::sync::Arc;

use usbguard_gui_core::presets::Busy;
use usbguard_gui_core::text::{Message, Tone};
use usbguard_gui_session::fake::FakeStore;
use usbguard_gui_session::{Answer, Event, PresetAction, PresetsEvent, Problem, StoreState};

use crate::common::{Frontend, Home, bus};

const KEYBOARD: &str = "allow id 046d:c31c";

fn saved_desk() -> Arc<FakeStore> {
    Arc::new(FakeStore::with(&[(
        "saved-desk",
        "Desk",
        &format!("{KEYBOARD}\n"),
    )]))
}

/// Asks for a change of the library and waits for its answer: the preset it made or changed, and how it ended.
fn change(
    app: &mut Frontend,
    action: PresetAction,
    ask: impl FnOnce(&usbguard_gui_session::Session),
) -> (String, Answer) {
    app.ui.mark();
    ask(app.ui.session());
    app.done(action)
}

#[test]
fn a_preset_is_made_from_the_connected_devices_copied_renamed_exported_and_deleted() {
    let bus = bus(true, &[KEYBOARD]);
    let store = saved_desk();
    let home = Home::new();
    let mut app = Frontend::start(&home, &bus, Arc::clone(&store));
    // what the page offers comes with the view: connected, the devices can be read for a preset
    let view = app.library("what the page offers", |view| {
        view.store == StoreState::Known && view.can_generate
    });
    assert!(view.can_rename && view.can_delete);

    // a preset of the devices connected and allowed now: the keyboard
    let (made, answer) = change(&mut app, PresetAction::Generate, |session| {
        session.generate_preset("Connected".to_owned());
    });
    assert_eq!(
        answer,
        Answer::done(Some(Message::Generated {
            preset: "Connected".to_owned()
        }))
    );
    let view = app.library("the preset made", |view| {
        view.row(&made).is_some() && view.busy != Some(Busy::ReadingDevices)
    });
    assert!(view.can_generate, "the devices are no longer being read");
    let rules = view.rules(&made).expect("the preset made");
    assert_eq!(rules.rows.len(), 1, "{rules:?}");
    assert!(rules.rows[0].0.raw.contains("046d:c31c"), "{rules:?}");

    // a copy under a name that is taken is refused with a warning, which the user puts right
    let (_, answer) = change(&mut app, PresetAction::Duplicate, |session| {
        session.duplicate_preset(made.clone(), "Desk".to_owned());
    });
    assert_eq!(answer.problem, Some(Problem::NameTaken));
    assert!(
        answer.tone == Tone::Warning && !answer.tone.stays() && answer.message.is_some(),
        "{answer:?}"
    );
    let (copy, answer) = change(&mut app, PresetAction::Duplicate, |session| {
        session.duplicate_preset(made.clone(), "Copy".to_owned());
    });
    assert!(answer.is_done(), "{answer:?}");
    let view = app.library("the copy", |view| view.row(&copy).is_some());
    assert_eq!(view.text_of(&copy), view.text_of(&made));

    // the copy is a draft: it is renamed here, with no password prompt
    let (renamed, answer) = change(&mut app, PresetAction::Rename, |session| {
        session.rename_preset(copy.clone(), "Travel".to_owned());
    });
    assert!(answer.is_done(), "{answer:?}");
    let view = app.library("the new name", |view| {
        view.row(&renamed).is_some_and(|row| row.name == "Travel")
    });
    let row = view.row(&renamed).expect("the renamed preset");
    assert!(row.can_export, "{row:?}");

    // exported: the file holds its rules as USBGuard reads them
    let file = home.path().join("travel.rules");
    let (_, answer) = change(&mut app, PresetAction::Export, |session| {
        session.export_preset(renamed.clone(), file.clone());
    });
    assert_eq!(
        answer,
        Answer::done(Some(Message::Exported {
            preset: "Travel".to_owned()
        }))
    );
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        view.text_of(&renamed)
    );

    // and deleted
    let (_, answer) = change(&mut app, PresetAction::Remove, |session| {
        session.remove_preset(renamed.clone());
    });
    assert!(answer.is_done(), "{answer:?}");
    app.library("the draft gone", |view| view.row(&renamed).is_none());

    // a saved preset is renamed and deleted in the Helper's store
    let (_, answer) = change(&mut app, PresetAction::Rename, |session| {
        session.rename_preset("saved-desk".to_owned(), "Office".to_owned());
    });
    assert!(answer.is_done(), "{answer:?}");
    assert_eq!(store.names(), ["Office"]);
    let view = app.library("the saved preset's new name", |view| {
        view.row("saved-desk")
            .is_some_and(|row| row.name == "Office")
    });
    assert!(view.presets.is_saved("saved-desk") && view.busy != Some(Busy::Working));
    let (_, answer) = change(&mut app, PresetAction::Remove, |session| {
        session.remove_preset("saved-desk".to_owned());
    });
    assert!(answer.is_done(), "{answer:?}");
    assert_eq!(store.names(), Vec::<String>::new());
    app.library("the saved preset gone", |view| {
        view.row("saved-desk").is_none()
    });
}

#[test]
fn an_imported_preset_is_not_reviewed_until_it_is_applied() {
    // without the Helper the presets are files, and a file is applied as it is
    let bus = bus(false, &[KEYBOARD]);
    let home = Home::new();
    let mut app = Frontend::start(&home, &bus, Arc::new(FakeStore::default()));
    app.library("the presets known", |view| {
        view.store == StoreState::Known && view.can_apply
    });

    // the file the user chose reaches the session as a path
    let file = home.path().join("open.conf");
    std::fs::write(&file, format!("{KEYBOARD}\nallow\n")).unwrap();
    let (id, answer) = change(&mut app, PresetAction::Import, |session| {
        session.import_preset(file.clone());
    });
    assert!(answer.is_done(), "{answer:?}");
    let view = app.library("the imported preset", |view| view.row(&id).is_some());
    let row = view.row(&id).expect("the imported preset");
    assert_eq!(
        answer.message,
        Some(Message::Imported {
            preset: row.name.clone()
        })
    );
    // its row says it was not reviewed and warns of its broad rule, which the page lists
    assert!(row.not_reviewed && row.warns(), "{row:?}");
    assert!(row.apply.enabled, "{row:?}");
    let broad: Vec<&str> = view
        .imported_broad
        .iter()
        .map(|broad| broad.rule.as_str())
        .collect();
    assert_eq!(broad, ["allow"]);

    // Apply shows first what it would do, from reads only
    app.ui.mark();
    app.ui.session().review_preset(id.clone());
    let (answer, review) = app.until("the review", |event| match event {
        Event::Presets(PresetsEvent::Reviewed {
            id: reviewed,
            answer,
            review,
        }) if *reviewed == id => Some((answer.clone(), review.clone())),
        _ => None,
    });
    assert!(answer.is_done(), "{answer:?}");
    let review = review.expect("what applying it would do");
    assert_eq!(review.lockout, None, "the keyboard stays allowed");
    assert_eq!(review.broad.len(), 1, "{review:?}");
    assert_eq!(
        (review.diff.added.len(), review.diff.removed.len()),
        (1, 0),
        "{review:?}"
    );
    // the review was the user's next action: the page no longer lists the broad rules
    let view = app.library("the broad rules gone", |view| {
        view.imported_broad.is_empty() && view.busy != Some(Busy::Working)
    });
    assert!(view.row(&id).is_some_and(|row| row.not_reviewed));
    assert_eq!(app.live_rules().len(), 1, "nothing was written");

    // applied, it is reviewed
    app.ui.mark();
    app.ui.session().apply_preset(id.clone(), false);
    let answer = app.until("the apply to end", |event| match event {
        Event::Presets(PresetsEvent::Applied { answer, .. }) => Some(answer.clone()),
        _ => None,
    });
    assert!(answer.is_done(), "{answer:?}");
    app.library("the preset reviewed", |view| {
        view.row(&id).is_some_and(|row| !row.not_reviewed)
    });
    assert_eq!(app.live_rules(), [KEYBOARD, "allow"]);
}

#[test]
fn the_preset_files_another_copy_of_the_app_changed_are_read_again() {
    let bus = bus(false, &[KEYBOARD]);
    let home = Home::new();
    let mut app = Frontend::start(&home, &bus, Arc::new(FakeStore::default()));
    app.library("the presets known", |view| view.store == StoreState::Known);
    let named =
        |app: &Frontend, name: &str| app.latest_library().rows.iter().any(|row| row.name == name);

    // another copy of the app, on the same directories, makes a preset
    let mut other = Frontend::start(&home, &bus, Arc::new(FakeStore::default()));
    let (_, answer) = change(&mut other, PresetAction::Create, |session| {
        session.create_preset("Elsewhere".to_owned(), format!("{KEYBOARD}\n"));
    });
    assert!(answer.is_done(), "{answer:?}");
    drop(other);
    assert!(!named(&app, "Elsewhere"), "not read yet");

    // a page that opens a preset asks for the files to be read again
    app.ui.mark();
    app.ui.session().reload_presets();
    app.library("the other copy's preset", |view| {
        view.rows.iter().any(|row| row.name == "Elsewhere")
    });
}

#[test]
fn a_store_that_could_not_be_read_is_read_again_on_retry() {
    let bus = bus(true, &[KEYBOARD]);
    let store = saved_desk();
    store.set_readable(false);
    let home = Home::new();
    let mut app = Frontend::start(&home, &bus, Arc::clone(&store));
    // the page says the saved presets could not be read, and offers Retry; nothing is saved until they are
    let view = app.library("the store's problem", |view| {
        matches!(view.store, StoreState::Unreadable(_))
    });
    assert!(!view.can_save);
    assert!(view.presets.get("saved-desk").is_none());

    store.set_readable(true);
    app.ui.mark();
    app.ui.session().read_saved_presets();
    let view = app.library("the saved presets", |view| {
        view.store == StoreState::Known && view.presets.is_saved("saved-desk")
    });
    assert!(view.can_save);
}
