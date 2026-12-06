//! First run: with an empty policy the session offers the connected devices, reviews what the
//! choice would write, writes the policy and allows them; or the user skips it.

use std::sync::Arc;

use usbguard_gui_core::daemon::PluggedDevice;
use usbguard_gui_core::first_run::Selection;
use usbguard_gui_session::fake::FakeStore;
use usbguard_gui_session::{Event, FirstRunEvent, Guide, Section};

use crate::common::{Frontend, Home, bus};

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

    app.ui.mark();
    app.ui.session().list_candidates();
    let (answer, candidates) = app.until("the devices to choose from", |event| match event {
        Event::FirstRun(FirstRunEvent::Loaded { answer, candidates }) => {
            Some((answer.clone(), candidates.clone()))
        }
        _ => None,
    });
    assert_eq!(answer.key, "ok");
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
    app.ui
        .session()
        .generate_policy(vec![keyboard], "the first policy".to_owned());
    let (answer, unfinished) = app.until("the policy written", |event| match event {
        Event::FirstRun(FirstRunEvent::Generated {
            answer, unfinished, ..
        }) => Some((answer.clone(), *unfinished)),
        _ => None,
    });
    assert_eq!((answer.key, unfinished), ("done", false), "{answer:?}");
    // the policy is judged empty or not when connecting: the page leaves when the frontend connects
    // again, as its first-run page does once the rules are written
    app.ui.session().retry();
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

fn reviewed(app: &mut Frontend) -> usbguard_gui_core::first_run::Review {
    app.until("the review", |event| match event {
        Event::FirstRun(FirstRunEvent::Reviewed {
            review: Some(review),
            ..
        }) => Some(review.clone()),
        _ => None,
    })
}
