//! First run: with an empty policy the session offers the connected devices, reviews what the
//! choice would write, writes the policy and allows them; or the user skips it. After each answer
//! the session takes the next step by itself (it reads the policy again, or looks for the record
//! of an interrupted change), and the frontend only follows the guide.

use std::sync::Arc;

use usbguard_gui_core::apply::{Journal, Store};
use usbguard_gui_core::daemon::PluggedDevice;
use usbguard_gui_core::first_run::{Offer, Selection};
use usbguard_gui_core::rule::parse_rule;
use usbguard_gui_core::text::Message;
use usbguard_gui_session::fake::FakeStore;
use usbguard_gui_session::{Asking, Event, FirstRunEvent, Guide, Problem, Section};

use crate::common::{Frontend, Home, bus};
use crate::questions::{asked, reply};

#[test]
fn the_policy_is_generated_from_the_connected_devices() {
    // a daemon with no rules, a keyboard and a flash drive connected, and no other input device
    let bus = bus(true, &[]);
    bus.bus().other_inputs = 0;
    let stick = bus.fake.plug(PluggedDevice::new(0x0781, 0x5567, "Cruzer"));
    let home = Home::new();
    let mut app = Frontend::start(&home, &bus, Arc::new(FakeStore::default()));
    app.until("the empty policy", |event| {
        (*event == Event::PolicyEmpty(true)).then_some(())
    });
    let guide = app.until("the page to write a first policy", |event| match event {
        Event::Guide(guide @ Guide::Generate) => Some(*guide),
        _ => None,
    });
    // which section it covers is the session's answer: the ones that read the daemon, not the presets
    assert_eq!(guide.over(Section::Devices), Guide::Generate);
    assert_eq!(guide.over(Section::Presets), Guide::None);
    assert_eq!(
        guide.explained(),
        None,
        "the first run's page is its own, not one core lays out"
    );

    // the session lists the devices by itself as the page comes up
    let (answer, candidates) = app.until("the devices to choose from", |event| match event {
        Event::FirstRun(FirstRunEvent::Loaded { answer, candidates }) => {
            Some((answer.clone(), candidates.clone()))
        }
        _ => None,
    });
    assert!(answer.is_done(), "{answer:?}");
    assert_eq!(candidates.len(), 2, "{candidates:?}");
    let mut choice = Selection::new(candidates);
    let keyboard = choice
        .entries()
        .iter()
        .map(|(candidate, _)| candidate.row.handle)
        .find(|handle| *handle != stick)
        .expect("the keyboard is listed");
    // the page's boxes: both devices are called out, so nothing is chosen at first, and ticking a
    // box answers the choice that the review is asked about
    assert_eq!(choice.chosen(), Vec::new());
    let at = choice
        .entries()
        .iter()
        .position(|(candidate, _)| candidate.row.handle == keyboard)
        .expect("the keyboard's row");
    assert_eq!(choice.set_chosen(at, true), Some(vec![keyboard]));
    assert_eq!(choice.set_chosen(at, true), None);
    assert_eq!(choice.set_chosen(at, false), Some(Vec::new()));

    // choosing nothing would leave nothing to type on: the review says so
    app.ui.mark();
    app.ui.session().review_choice(Vec::new());
    let review = reviewed(&mut app);
    assert!(review.lockout.is_some(), "{review:?}");

    // the keyboard alone is fine
    app.ui.mark();
    let chosen = choice.set_chosen(at, true).expect("the keyboard is ticked");
    app.ui.session().review_choice(chosen);
    let review = reviewed(&mut app);
    assert_eq!(review.lockout, None);
    assert_eq!(review.rules.len(), 1, "{:?}", review.rules);

    app.ui.mark();
    app.ui.session().generate_policy(vec![keyboard]);
    // the page goes by what the session says runs: while the rules are written it offers nothing and says that
    // the password prompts wait
    let writing = app.until("the rules being written", |event| match event {
        Event::FirstRun(FirstRunEvent::Busy(work)) => Some(Offer::of(Some(&review), *work)),
        _ => None,
    });
    assert!(
        writing.waiting && !writing.apply && !writing.choose,
        "{writing:?}"
    );
    let (answer, unfinished) = app.until("the policy written", |event| match event {
        Event::FirstRun(FirstRunEvent::Generated {
            answer, unfinished, ..
        }) => Some((answer.clone(), *unfinished)),
        _ => None,
    });
    assert!(answer.is_done() && !unfinished, "{answer:?}");
    // the policy is judged empty or not when connecting: the session connects again by itself
    // once the rules are written, and the page leaves
    app.until("the policy no longer empty", |event| {
        (*event == Event::PolicyEmpty(false)).then_some(())
    });
    app.until("the page gone", |event| {
        (*event == Event::Guide(Guide::None)).then_some(())
    });
    let live = app.live_rules();
    assert_eq!(live.len(), 1, "{live:?}");
    assert!(live[0].contains("046d:c31c"));
}

#[test]
fn skipping_the_first_policy_leaves_the_page() {
    let bus = bus(true, &[]);
    let home = Home::new();
    let mut app = Frontend::start(&home, &bus, Arc::new(FakeStore::default()));
    app.until("the page to write a first policy", |event| {
        (*event == Event::Guide(Guide::Generate)).then_some(())
    });
    app.ui.mark();
    app.ui.session().skip_first_run();
    app.until("the page gone", |event| {
        (*event == Event::Guide(Guide::None)).then_some(())
    });
    assert_eq!(app.live_rules().len(), 0, "nothing was written");
}

#[test]
fn a_first_policy_stopped_by_an_interrupted_change_is_settled_and_the_guide_moves_on() {
    let bus = bus(true, &[]);
    let home = Home::new();
    let mut app = Frontend::start(&home, &bus, Arc::new(FakeStore::default()));
    app.until("the page to write a first policy", |event| {
        (*event == Event::Guide(Guide::Generate)).then_some(())
    });
    // another copy of the app was cut off in a change meanwhile, before it wrote anything
    Store::in_state_dir(&home.dirs())
        .expect("a state directory")
        .write(&Journal {
            old: Vec::new(),
            target: vec![parse_rule("allow id 1234:5678").unwrap()],
        })
        .unwrap();

    // writing a policy is stopped by it: the session looks for the record, and its page follows
    let keyboard = app.until("the devices to choose from", |event| match event {
        Event::FirstRun(FirstRunEvent::Loaded { candidates, .. }) => candidates
            .first()
            .map(|(candidate, _)| candidate.row.handle),
        _ => None,
    });
    app.ui.session().generate_policy(vec![keyboard]);
    let answer = app.until("the answer", |event| match event {
        Event::FirstRun(FirstRunEvent::Generated { answer, .. }) => Some(answer.clone()),
        _ => None,
    });
    assert_eq!(answer.problem, Some(Problem::Pending));
    assert_eq!(answer.message, None, "nothing to tell on this page");
    let found = app.until("the interrupted change", |event| match event {
        Event::FirstRun(FirstRunEvent::Checked {
            interrupted: Some(found),
            ..
        }) => Some(found.clone()),
        _ => None,
    });
    assert_eq!((found.old, found.target), (0, 1));
    app.until("the page of the interrupted change", |event| {
        (*event == Event::Guide(Guide::Interrupted)).then_some(())
    });

    // the old rules are put back: the session looks again and connects again, and with nothing
    // left to settle and the policy still empty the first-run page is back
    app.ui.mark();
    app.ui.session().settle_interrupted(true);
    let answer = app.until("the change settled", |event| match event {
        Event::FirstRun(FirstRunEvent::Settled { answer, .. }) => Some(answer.clone()),
        _ => None,
    });
    assert!(answer.is_done(), "{answer:?}");
    app.until("nothing left to settle", |event| match event {
        Event::FirstRun(FirstRunEvent::Checked { interrupted, .. }) => {
            interrupted.is_none().then_some(())
        }
        _ => None,
    });
    app.until("the page to write a first policy again", |event| {
        (*event == Event::Guide(Guide::Generate)).then_some(())
    });
    // and its devices are listed again, with no call from the frontend
    app.until("the devices to choose from again", |event| {
        matches!(event, Event::FirstRun(FirstRunEvent::Loaded { .. })).then_some(())
    });
    assert_eq!(app.live_rules().len(), 0, "nothing was written");
}

#[test]
fn a_section_shown_under_the_first_run_s_page_lists_the_devices_again() {
    let bus = bus(true, &[]);
    let home = Home::new();
    let mut app = Frontend::start(&home, &bus, Arc::new(FakeStore::default()));
    app.until("the page to write a first policy", |event| {
        (*event == Event::Guide(Guide::Generate)).then_some(())
    });
    let listed = |app: &mut Frontend| {
        app.until("the devices to choose from", |event| match event {
            Event::FirstRun(FirstRunEvent::Loaded { candidates, .. }) => Some(candidates.len()),
            _ => None,
        })
    };
    assert_eq!(listed(&mut app), 1);
    reviewed(&mut app);
    // a device is plugged in while the user looks at the presets, which the page does not cover; back on a
    // section it covers, the frontend only says which section shows
    app.ui.session().section_shown(Section::Presets);
    let _stick = bus.fake.plug(PluggedDevice::new(0x0781, 0x5567, "Cruzer"));
    app.ui.mark();
    app.ui.session().section_shown(Section::Devices);
    assert_eq!(listed(&mut app), 2);
    reviewed(&mut app);
    // from one section under the page to another the page stays up, and what the user ticked with it
    let from = app.ui.seen().len();
    app.ui.session().section_shown(Section::Rules);
    app.ui.run_for(std::time::Duration::from_millis(200));
    assert!(
        !app.ui.seen()[from..]
            .iter()
            .any(|event| matches!(event, Event::FirstRun(FirstRunEvent::Loaded { .. }))),
        "nothing is listed again"
    );
}

#[test]
fn a_way_out_of_an_interrupted_change_that_locks_out_is_asked_from_the_session_s_answer() {
    // the keyboard is the only input device, allowed by the one rule a change was adding when it was cut off
    let bus = bus(true, &["allow id 046d:c31c"]);
    bus.bus().other_inputs = 0;
    let home = Home::new();
    Store::in_state_dir(&home.dirs())
        .expect("a state directory")
        .write(&Journal {
            old: Vec::new(),
            target: vec![parse_rule("allow id 046d:c31c").unwrap()],
        })
        .unwrap();
    let mut app = Frontend::start(&home, &bus, Arc::new(FakeStore::default()));
    app.until("the page of the interrupted change", |event| {
        (*event == Event::Guide(Guide::Interrupted)).then_some(())
    });

    // the frontend sends the way the user chose: putting the old rules back would leave nothing to type on, so the
    // session refuses it and asks its question, finished, holding the way out for the answer
    let settled = |app: &mut Frontend| {
        app.until("the answer", |event| match event {
            Event::FirstRun(FirstRunEvent::Settled { answer }) => Some(answer.clone()),
            _ => None,
        })
    };
    app.ui.mark();
    app.ui.session().settle_interrupted(true);
    let answer = settled(&mut app);
    assert_eq!(answer.problem, Some(Problem::Lockout));
    let (serial, question) = asked(&mut app, Asking::Settle);
    let Message::LockoutSettle { names } = &question.text else {
        panic!("{question:?}");
    };
    assert_eq!(names.len(), 1, "{names:?}");
    assert_eq!(question, Message::settle_lockout(true, names));
    assert_eq!(app.live_rules().len(), 1, "nothing was written");

    // confirmed in the dialog, it goes through
    reply(&mut app, Asking::Settle, serial, true);
    let answer = settled(&mut app);
    assert!(answer.is_done(), "{answer:?}");
    assert_eq!(app.live_rules().len(), 0, "the old rules are back");
}

fn reviewed(app: &mut Frontend) -> usbguard_gui_core::first_run::Review {
    app.until("the review", |event| match event {
        Event::FirstRun(FirstRunEvent::Reviewed {
            review: Some(review),
            ..
        }) => Some(review.clone()),
        _ => None,
    })
}
