//! The page of an interrupted change whose record cannot be read: it says why and offers Retry, which looks for
//! the record again.

use std::sync::Arc;

use usbguard_gui_core::apply::Store;
use usbguard_gui_session::fake::FakeStore;
use usbguard_gui_session::{Answer, Event, FirstRunEvent, Guide, Problem};

use crate::common::{Frontend, Home, bus};

/// Waits for the look for an interrupted change to end.
fn checked(app: &mut Frontend) -> (Answer, bool) {
    app.until("the look for an interrupted change", |event| match event {
        Event::FirstRun(FirstRunEvent::Checked {
            answer,
            interrupted,
        }) => Some((answer.clone(), interrupted.is_some())),
        _ => None,
    })
}

#[test]
fn a_record_that_cannot_be_read_is_looked_for_again_on_retry() {
    let bus = bus(true, &["allow id 046d:c31c"]);
    let home = Home::new();
    // what is where the record of a change is kept is no record
    let record = Store::in_state_dir(&home.dirs()).expect("a state directory");
    let file = record.path().to_owned();
    std::fs::create_dir_all(file.parent().expect("the state directory")).unwrap();
    std::fs::write(&file, "not a record\n").unwrap();

    let mut app = Frontend::start(&home, &bus, Arc::new(FakeStore::default()));
    let (answer, found) = checked(&mut app);
    assert_eq!(answer.problem, Some(Problem::Journal));
    assert!(!found);
    // the page shows why in place of the two ways out
    assert!(answer.journal_problem().is_some(), "{answer:?}");
    app.until("the page of the interrupted change", |event| {
        (*event == Event::Guide(Guide::Interrupted)).then_some(())
    });

    // the file is put out of the way, and Retry looks again: nothing is left, and the page goes
    std::fs::remove_file(&file).unwrap();
    app.ui.mark();
    app.ui.session().retry_interrupted();
    let (answer, found) = checked(&mut app);
    assert!(answer.is_done() && !found, "{answer:?}");
    assert_eq!(answer.journal_problem(), None);
    app.until("the page gone", |event| {
        (*event == Event::Guide(Guide::None)).then_some(())
    });
}
