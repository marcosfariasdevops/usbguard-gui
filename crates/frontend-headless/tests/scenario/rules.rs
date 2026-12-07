//! The Rules page: what it shows in place of the list follows the connection and the listings the session
//! sends, as a frontend keeps them.

use std::sync::Arc;
use std::time::Duration;

use usbguard_gui_core::connection::State;
use usbguard_gui_core::rules_view::Status;
use usbguard_gui_core::text::{Message, RowText, Text};
use usbguard_gui_session::fake::FakeStore;
use usbguard_gui_session::{Event, Guide, Rules, Section};

use crate::common::{Frontend, Home, bus};

/// What the page shows in place of the list after `events`, kept the way a frontend keeps it: whether the daemon
/// is reached, whether a listing arrived since, whether the last one failed, and how many rules it has.
fn status(events: &[Event]) -> Option<Status> {
    let (mut connected, mut loaded, mut failed, mut rules) = (false, false, false, 0);
    for event in events {
        match event {
            Event::Connection(state) => connected = state.is_connected(),
            Event::Rules(Rules::Listed { rows, .. }) => {
                (loaded, failed, rules) = (true, false, rows.len());
            }
            Event::Rules(Rules::Failed(_)) => failed = true,
            Event::Rules(Rules::Cleared) => (loaded, failed, rules) = (false, false, 0),
            _ => {}
        }
    }
    Status::of(connected, loaded, failed, rules)
}

/// How many events there are up to and including the last one `wanted` takes.
fn up_to(events: &[Event], wanted: impl Fn(&Event) -> bool) -> usize {
    events.iter().rposition(wanted).map_or(0, |at| at + 1)
}

#[test]
fn the_rules_are_listed_again_when_the_frontend_says_their_section_shows() {
    let bus = bus(true, &["allow id 046d:c31c"]);
    let home = Home::new();
    let mut app = Frontend::start(&home, &bus, Arc::new(FakeStore::default()));
    app.until("the Rules page itself", |event| {
        (*event == Event::Guide(Guide::Checking)).then_some(())
    });
    app.ui.mark();
    app.until("no guide page over it", |event| {
        (*event == Event::Guide(Guide::None)).then_some(())
    });
    // every listing asked for so far has arrived
    app.live_rules();
    app.ui.run_for(Duration::from_millis(200));
    // the daemon says nothing when its rules change, so the frontend says the section shows and the session lists
    app.ui.mark();
    app.ui.session().section_shown(Section::Rules);
    listed(&mut app);
}

fn listed(app: &mut Frontend) {
    app.until("the rules listed", |event| {
        matches!(event, Event::Rules(Rules::Listed { .. })).then_some(())
    });
}

#[test]
fn the_page_says_not_connected_then_loading_then_no_rules_or_the_list() {
    // a daemon with no rules
    let bus = bus(true, &[]);
    let home = Home::new();
    let mut app = Frontend::start(&home, &bus, Arc::new(FakeStore::default()));
    assert_eq!(status(&[]), Some(Status::NotConnected), "before any event");
    listed(&mut app);
    let seen = app.ui.seen().to_vec();
    let connected = up_to(&seen, |event| {
        matches!(event, Event::Connection(State::Connected { .. }))
    });
    assert_eq!(
        status(&seen[..connected]),
        Some(Status::Loading),
        "reached, and no listing yet"
    );
    assert_eq!(status(&seen), Some(Status::Empty));

    // the daemon goes: not connected, whatever was listed
    app.ui.mark();
    bus.stop();
    app.until("the daemon gone", |event| {
        matches!(event, Event::Connection(state) if !state.is_connected()).then_some(())
    });
    assert_eq!(status(app.ui.seen()), Some(Status::NotConnected));

    // and comes back
    app.ui.mark();
    bus.start();
    listed(&mut app);
    assert_eq!(status(app.ui.seen()), Some(Status::Empty));
    drop(app);

    // a daemon with a rule: the list shows
    let bus = crate::common::bus(true, &["allow id 046d:c31c"]);
    let mut app = Frontend::start(&home, &bus, Arc::new(FakeStore::default()));
    listed(&mut app);
    assert_eq!(status(app.ui.seen()), None);
    // its row comes with what the rule does and its facts line, worded by core: a frontend shows the two
    let row = app
        .ui
        .seen()
        .iter()
        .rev()
        .find_map(|event| match event {
            Event::Rules(Rules::Listed { rows, .. }) => rows.first().cloned(),
            _ => None,
        })
        .expect("the rule's row");
    let english = |message: &Message| Text::english().show(message).text;
    assert_eq!(
        RowText::rule_decision(&row).shown(english),
        "Allow any device of this model"
    );
    assert_eq!(Message::rule_details(&row), None, "it names nothing else");
}
