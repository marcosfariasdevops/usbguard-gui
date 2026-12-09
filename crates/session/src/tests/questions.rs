//! The questions the session thread asks and holds (#365): a Block, a rule's delete and Locked that would leave no
//! keyboard or mouse reach the frontend finished, the session makes the change once the frontend confirms, and
//! withdraws the question when its device or rule is gone.

use usbguard_gui_core::connection::fake::FakeBus;
use usbguard_gui_core::daemon::{Daemon, DeviceHandle, DeviceTarget, FakeDaemon, PluggedDevice};
use usbguard_gui_core::devices::{Action, Outcome};
use usbguard_gui_core::guard::Certainty;
use usbguard_gui_core::protection::{self, Protection, Wanted};
use usbguard_gui_core::rule::parse_rule;
use usbguard_gui_core::text::pages::{Page, devices};
use usbguard_gui_core::text::{Message, Question, RowText, RulePage};

use super::Frontend;
use crate::{Asking, Event, Order, Rules};

/// The only keyboard, allowed by the policy's one rule, and a Helper.
fn only_keyboard() -> (FakeBus, DeviceHandle) {
    let rule = parse_rule("allow id 046d:c31c").expect("a rule");
    let bus = FakeBus::new(true, true).with_fake(FakeDaemon::new().with_rule_file(vec![rule]));
    bus.bus().helper = Some(true);
    let keyboard = bus
        .fake
        .plug(PluggedDevice::new(0x046d, 0xc31c, "Keyboard"));
    futures_executor::block_on(
        bus.fake
            .apply_device_policy(keyboard, DeviceTarget::Allow, false),
    )
    .unwrap();
    (bus, keyboard)
}

impl Frontend {
    /// The question of `asking` the session asks, with the serial its answer gives back.
    fn asked(&mut self, asking: Asking) -> (u64, Question) {
        self.until(&format!("{asking:?}'s question"), |event| match event {
            Event::Asked {
                asking: asked,
                serial,
                question,
            } if *asked == asking => Some((*serial, question.clone())),
            _ => None,
        })
    }

    fn withdrawn(&mut self, asking: Asking) {
        self.until(&format!("{asking:?} withdrawn"), |event| {
            (*event == Event::Withdrawn(asking)).then_some(())
        });
    }

    fn device_finished(&mut self) -> Outcome {
        self.until("a device request's end", |event| match event {
            Event::DeviceFinished { outcome, .. } => Some(outcome.clone()),
            _ => None,
        })
    }
}

#[test]
fn a_block_of_the_only_keyboard_is_asked_and_made_once_confirmed() {
    let (bus, keyboard) = only_keyboard();
    let mut ui = Frontend::start(&bus);
    ui.connected();

    ui.mark();
    ui.session.act(keyboard, Action::Block);
    let (serial, question) = ui.asked(Asking::Block);
    let Message::LockoutBlock { names, .. } = &question.text else {
        panic!("{question:?}");
    };
    assert_eq!(
        question,
        Message::block_lockout(
            Certainty::Certain,
            RowText::device_in_sentence("Keyboard"),
            names
        )
    );
    assert!(question.risky);

    // cancelled: the device stays allowed, and the session says so in passing
    ui.mark();
    ui.session.answer(Asking::Block, serial, false);
    let said = ui.until("the cancel said", |event| match event {
        Event::Window(Order::Say(message)) => Some(message.clone()),
        _ => None,
    });
    assert_eq!(
        said,
        Message::Page(Page::Devices(devices::Page::NotBlocked {
            device: Box::new(RowText::device_in_sentence("Keyboard")),
        }))
    );
    // an answer to a question no longer open does nothing
    ui.session.answer(Asking::Block, serial, true);

    ui.mark();
    ui.session.act(keyboard, Action::Block);
    let (serial, _) = ui.asked(Asking::Block);
    ui.mark();
    ui.session.answer(Asking::Block, serial, true);
    assert_eq!(ui.device_finished(), Outcome::Done);
}

#[test]
fn a_block_question_is_withdrawn_when_the_device_goes() {
    let (bus, keyboard) = only_keyboard();
    let mut ui = Frontend::start(&bus);
    ui.connected();
    ui.mark();
    ui.session.act(keyboard, Action::Block);
    ui.asked(Asking::Block);
    ui.mark();
    bus.fake.unplug(keyboard);
    ui.withdrawn(Asking::Block);
}

#[test]
fn deleting_the_only_keyboards_rule_is_asked_and_withdrawn_when_the_rule_goes() {
    let (bus, _) = only_keyboard();
    let mut ui = Frontend::start(&bus);
    ui.connected();
    ui.session.refresh_rules();
    let (id, label) = ui.until("the rule listed", |event| match event {
        Event::Rules(Rules::Listed { rows, .. }) => {
            rows.first().map(|row| (row.id, row.label().to_owned()))
        }
        _ => None,
    });

    ui.mark();
    ui.session.remove_rule(id);
    let (_, question) = ui.asked(Asking::Delete);
    let Message::LockoutDelete {
        certainty, names, ..
    } = &question.text
    else {
        panic!("{question:?}");
    };
    assert_eq!(
        question,
        Message::delete_lockout(
            *certainty,
            RowText::rule_in_sentence(&label, RulePage::Rules),
            names
        )
    );

    // the rule goes by another hand: the question has nothing left to delete
    futures_executor::block_on(bus.fake.remove_rule(id)).unwrap();
    ui.mark();
    ui.session.refresh_rules();
    ui.withdrawn(Asking::Delete);
}

#[test]
fn locked_that_would_stop_the_only_keyboard_is_asked_and_made_once_confirmed() {
    let (bus, _) = only_keyboard();
    let mut ui = Frontend::start(&bus);
    ui.connected();
    ui.protection("Protected", |view| {
        view.shown == Some(Protection::Protected)
    });

    ui.mark();
    ui.session.protect(Wanted::Locked, false);
    let (serial, question) = ui.asked(Asking::Lock);
    let Message::Page(usbguard_gui_core::text::pages::Page::App(
        usbguard_gui_core::text::pages::app::Page::Locked { names },
    )) = &question.text
    else {
        panic!("{question:?}");
    };
    assert_eq!(question, Message::lock_lockout(names));

    ui.mark();
    ui.session.answer(Asking::Lock, serial, true);
    let outcome = ui.until("Locked", |event| match event {
        Event::Protected { outcome, .. } => Some(outcome.clone()),
        _ => None,
    });
    assert_eq!(outcome, protection::Outcome::Done);
}

#[test]
fn an_answer_to_a_question_asked_again_since_does_nothing() {
    let (bus, keyboard) = only_keyboard();
    let mut ui = Frontend::start(&bus);
    ui.connected();
    ui.mark();
    ui.session.act(keyboard, Action::Block);
    let (first, _) = ui.asked(Asking::Block);
    // asked again, as from the tray while the first dialog is still open: the newer question is the open one
    ui.mark();
    ui.session.act(keyboard, Action::Block);
    let (second, _) = ui.asked(Asking::Block);
    assert_ne!(first, second);

    ui.mark();
    ui.session.answer(Asking::Block, first, true);
    let seen = ui.run_for(std::time::Duration::from_millis(200));
    assert!(
        !seen
            .iter()
            .any(|event| matches!(event, Event::DeviceFinished { .. })),
        "the first question's answer made no change: {seen:?}"
    );
    ui.mark();
    ui.session.answer(Asking::Block, second, true);
    assert_eq!(ui.device_finished(), Outcome::Done);
}

#[test]
fn a_lock_question_is_withdrawn_when_the_daemon_goes() {
    let (bus, _) = only_keyboard();
    let mut ui = Frontend::start(&bus);
    ui.connected();
    ui.protection("Protected", |view| {
        view.shown == Some(Protection::Protected)
    });
    ui.mark();
    ui.session.protect(Wanted::Locked, false);
    let (serial, _) = ui.asked(Asking::Lock);
    ui.mark();
    bus.stop();
    ui.withdrawn(Asking::Lock);
    // an answer to it now makes no change
    ui.mark();
    ui.session.answer(Asking::Lock, serial, true);
    let seen = ui.run_for(std::time::Duration::from_millis(200));
    assert!(
        !seen
            .iter()
            .any(|event| matches!(event, Event::Protected { .. })),
        "{seen:?}"
    );
}
