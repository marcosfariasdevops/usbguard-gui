//! The windows, dialogs and pages, created under a display: a template child named in Rust and missing in its
//! Blueprint file fails here, not when a user opens it (ADR 0030). GTK runs on one thread, so this is one test.

use adw::prelude::*;
use gtk::gio;
use usbguard_gui_core::activity::{self, Entry};
use usbguard_gui_core::apply::Live;
use usbguard_gui_core::connection::State;
use usbguard_gui_core::devices::{Action, Change, Kind, Link, Outcome, Row};
use usbguard_gui_core::first_run::{Candidate, Choice, Interrupted, Piece, Review, Work};
use usbguard_gui_core::guard::{Certainty, Lockout, When};
use usbguard_gui_core::policy::Scope;
use usbguard_gui_core::ports;
use usbguard_gui_core::protection::{self, Protection, Wanted};
use usbguard_gui_core::rule::Target;
use usbguard_gui_core::rules_view::{self, Reach, Removal, RemoveOutcome};
use usbguard_gui_core::store;
use usbguard_gui_session::{
    ActivityView, Answer, Asking, DeviceAsk, DeviceHandle, DeviceTarget, Error, Event,
    FirstRunEvent, Guide, Order, Problem, ProtectionView, RuleId, Rules, RulesOffer,
};

use crate::window::Window;

#[test]
fn the_window_its_pages_and_dialogs_build() {
    assert!(
        gtk::init().is_ok(),
        "no display: run the tests under one (xvfb-run)"
    );
    adw::init().ok();
    crate::register_resources();
    let app = adw::Application::builder()
        .application_id("dev.marcosfarias.UsbguardGui.Gnome.Tests")
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    // why: a window joins an application once its startup has run, which registering emits
    assert!(app.register(None::<&gio::Cancellable>).is_ok());
    let window = Window::new(&app);

    // no state yet: no banner, the first section
    assert_eq!(window.banner_words(), None);
    assert_eq!(window.page().0, "devices");

    // each state the daemon can be in has its banner, and Connected none
    for state in [
        State::Connecting,
        State::NotRunning,
        State::NotInstalled,
        State::Incompatible("no".into()),
        State::ReadsDenied,
        State::Error(String::new()),
        State::Error("refused".into()),
    ] {
        window.handle(&Event::Connection(state.clone()));
        let words = window.banner_words();
        assert!(words.is_some_and(|words| !words.is_empty()), "{state:?}");
    }
    window.handle(&Event::Connection(State::Connected { devices: vec![] }));
    assert_eq!(window.banner_words(), None);

    // a guide page for each state that has one, in place of the sections that read the daemon
    for guide in [
        Guide::NotInstalled,
        Guide::NotRunning,
        Guide::Incompatible,
        Guide::ReadsDenied,
    ] {
        window.handle(&Event::Guide(guide));
        let (page, title) = window.page();
        assert_eq!(page, "guide", "{guide:?}");
        assert!(!title.is_empty(), "{guide:?}");
        // the page lays out what core says it holds: its heading, then each command and line in order
        let content = guide.explained().expect("a page core has").content();
        let (heading, pieces) = window.pages().guide.state();
        assert_eq!(heading, crate::text::plain(&content.heading), "{guide:?}");
        let wanted: Vec<(bool, String)> = content
            .pieces
            .iter()
            .map(|piece| match piece {
                Piece::Command { command, .. } => (true, (*command).to_owned()),
                Piece::Line(line) => (false, crate::text::plain(line)),
            })
            .collect();
        assert_eq!(pieces, wanted, "{guide:?}");
    }
    window.choose(2);
    assert_eq!(
        window.page().0,
        "presets",
        "Presets stays open beside a guide page"
    );
    // Clear is for the Activity page and has entries to clear only then (the window's own action, not the widget's)
    assert!(!gio::prelude::ActionGroupExt::is_action_enabled(
        &window,
        "clear-activity"
    ));
    // a page's shortcut counts only while that page shows
    let keys = |window: &Window| {
        (
            gio::prelude::ActionGroupExt::is_action_enabled(window, "new-preset"),
            gio::prelude::ActionGroupExt::is_action_enabled(window, "refresh-ports"),
        )
    };
    assert_eq!(keys(&window), (true, false));
    // Ports behind a guide page is not Ports
    window.choose(3);
    assert_eq!(keys(&window), (false, false));
    window.handle(&Event::Guide(Guide::None));
    assert_eq!(keys(&window), (false, true));
    window.handle(&Event::Guide(Guide::ReadsDenied));
    window.choose(2);
    window.choose(1);
    assert_eq!(window.page().0, "guide");
    window.handle(&Event::Guide(Guide::Checking));
    assert_eq!(window.page().0, "checking");
    window.handle(&Event::Guide(Guide::None));
    assert_eq!(window.page().0, "rules");

    devices(&window);
    activity(&window);
    protection(&window);
    rules(&window);
    interrupted(&window);
    generate(&window);
    ports(&window);
    port_devices(&window);
    presets(&window);
    preset_editor(&window);
    settings();

    // the session hides the window as it closes, and the app runs on; it shows it again
    window.handle(&Event::Window(Order::Hide));
    assert!(!window.is_visible());
    window.handle(&Event::Window(Order::Show));
    assert!(window.is_visible());

    let about = crate::about_dialog();
    assert!(!about.comments().is_empty());
}

fn row(handle: u32, name: &str, state: DeviceTarget) -> Row {
    Row {
        handle: DeviceHandle(handle),
        name: name.into(),
        vendor: "Logitech, Inc.".into(),
        product: String::new(),
        id: "046d:c52b".into(),
        kinds: vec![Kind::Keyboard, Kind::Mouse],
        port: "1-2".into(),
        state,
        scope: Scope::AnyOfModel,
        input: true,
        unreadable: false,
        link: Link::Computer,
    }
}

/// The Devices page plays the session's changes in order, shows what core says each row offers and asks what it
/// should.
fn devices(window: &Window) {
    let pages = window.pages();
    let keyboard = row(1, "Receiver", DeviceTarget::Allow);
    let stick = row(2, "", DeviceTarget::Block);
    // the blocked devices come first, in a list of their own
    window.handle(&Event::Devices {
        rows: vec![stick.clone(), keyboard.clone()],
        changes: vec![Change::Insert(0), Change::Insert(1)],
    });
    assert_eq!(pages.devices.titles(), ["046d:c52b", "Receiver"]);
    assert_eq!(pages.devices.groups(), [(1, true), (1, true)]);
    // what a row offers is core's: Allow is off for a device allowed already
    assert_eq!(
        pages.devices.offers(),
        [
            [true, true, true, true, true],
            [false, true, true, true, true]
        ]
    );
    // the button does what the state asks for, and the menu has the others
    assert_eq!(
        pages.devices.controls(),
        [("device.allow".into(), 2), ("device.block".into(), 1)]
    );
    let mut renamed = keyboard.clone();
    renamed.name = "Unifying receiver".into();
    window.handle(&Event::Devices {
        rows: vec![stick.clone(), renamed.clone()],
        changes: vec![Change::Update(1)],
    });
    assert_eq!(pages.devices.titles(), ["046d:c52b", "Unifying receiver"]);
    // a device with no name and no ID, and one this app cannot read, are headed by the words for them
    let mut bare = stick.clone();
    bare.id.clear();
    let mut odd = row(3, "block id 1 odd", DeviceTarget::Block);
    odd.unreadable = true;
    window.handle(&Event::Devices {
        rows: vec![bare, odd, renamed.clone()],
        changes: vec![Change::Update(0), Change::Insert(1)],
    });
    assert_eq!(pages.devices.groups(), [(2, true), (1, true)]);
    assert_eq!(
        pages.devices.offers()[1],
        [true, true, false, false, false],
        "no Allow always and no badge for a device this app cannot read"
    );
    let titles = pages.devices.titles();
    assert!(!titles[0].is_empty() && titles[0] != "046d:c52b");
    assert!(!titles[1].is_empty() && titles[1] != "block id 1 odd");
    assert_ne!(titles[0], titles[1]);
    window.handle(&Event::Devices {
        rows: vec![stick.clone(), renamed.clone()],
        changes: vec![Change::Remove(1), Change::Update(0)],
    });
    assert_eq!(pages.devices.titles(), ["046d:c52b", "Unifying receiver"]);

    window.handle(&Event::Busy(true));
    assert_eq!(pages.devices.open_state(), (true, false, false));
    assert_eq!(
        pages.devices.offers(),
        [[false, false, false, true, true]; 2],
        "one prompt at a time"
    );
    window.handle(&Event::Busy(false));
    assert_eq!(pages.devices.offers()[0], [true, true, true, true, true]);

    // a device that is allowed moves to the other list, and an empty group does not show
    let mut allowed = stick.clone();
    allowed.state = DeviceTarget::Allow;
    window.handle(&Event::Devices {
        rows: vec![renamed.clone(), allowed],
        changes: vec![Change::Remove(0), Change::Insert(1)],
    });
    assert_eq!(pages.devices.titles(), ["Unifying receiver", "046d:c52b"]);
    assert_eq!(pages.devices.groups(), [(0, false), (2, true)]);
    window.handle(&Event::Devices {
        rows: vec![stick.clone(), renamed],
        changes: vec![Change::Remove(1), Change::Insert(0)],
    });

    window.handle(&Event::Window(Order::show_device(
        DeviceHandle(2),
        DeviceAsk::AllowAlways,
    )));
    assert_eq!(window.page().0, "devices");
    assert_eq!(pages.devices.open_state(), (false, true, false));
    // which sentence the question shows is core's
    let device = crate::text::row(&usbguard_gui_core::text::RowText::device_in_sentence(
        stick.label(),
    ));
    assert_eq!(
        pages.devices.always_says(),
        Some(crate::text::plain(
            &usbguard_gui_core::text::Message::always_question(&stick, &device, false)
        ))
    );
    block_question(window, &keyboard);
    window.handle(&Event::Connection(State::NotRunning));
    window.handle(&Event::Devices {
        rows: vec![],
        changes: vec![Change::Remove(0)],
    });
    assert_eq!(pages.devices.titles(), Vec::<String>::new());
}

/// A Block that needs confirmation asks nothing by itself: the session's question follows, finished, and the session
/// withdraws it; a device that goes takes Allow always's question with it.
fn block_question(window: &Window, keyboard: &Row) {
    let pages = window.pages();
    window.handle(&Event::DeviceFinished {
        handle: DeviceHandle(1),
        action: Action::Block,
        outcome: Outcome::NeedsConfirmation {
            lockout: Lockout {
                certainty: Certainty::Certain,
                when: When::Now,
                devices: vec![],
            },
            names: vec!["Unifying receiver".into()],
        },
        row: Some(keyboard.clone()),
    });
    assert_eq!(pages.devices.open_state(), (false, true, false));
    window.handle(&Event::Asked {
        asking: Asking::Block,
        serial: 1,
        question: usbguard_gui_core::text::Message::block_lockout(
            Certainty::Certain,
            usbguard_gui_core::text::RowText::device_in_sentence(keyboard.label()),
            &["Unifying receiver".into()],
        ),
    });
    assert_eq!(pages.devices.open_state(), (false, true, true));
    window.handle(&Event::Devices {
        rows: vec![keyboard.clone()],
        changes: vec![Change::Remove(0)],
    });
    assert_eq!(pages.devices.open_state(), (false, false, true));
    window.handle(&Event::Withdrawn(Asking::Block));
    assert_eq!(pages.devices.open_state(), (false, false, false));
}

/// The Activity page lists the newest first.
fn activity(window: &Window) {
    let pages = window.pages();
    let entry = |device: &str, event| Entry {
        time: 1_700_000_000,
        device: device.into(),
        port: "1-2".into(),
        event,
    };
    window.handle(&Event::Activity(ActivityView {
        entries: vec![
            entry("Old", activity::Event::PluggedBlocked),
            entry("", activity::Event::Allow),
        ],
        problem: Some(store::Problem::Unreadable("bad".into())),
        path: None,
    }));
    let (titles, problem) = pages.activity.titles();
    assert_eq!(titles.len(), 2);
    assert_eq!(titles[1], "Old", "newest first");
    assert!(problem);
    assert_eq!(pages.activity.days(), 1);

    // each day has its own group
    let mut later = entry("Later", activity::Event::Allow);
    later.time += 2 * 86_400;
    window.handle(&Event::Activity(ActivityView {
        entries: vec![entry("Old", activity::Event::PluggedBlocked), later],
        problem: None,
        path: None,
    }));
    assert_eq!(pages.activity.titles().0, ["Later", "Old"]);
    assert_eq!(pages.activity.days(), 2);
}

/// A GIO menu has no tooltips: the Custom banner says why Protected is not offered, after what Custom means.
fn reason_in_banner(window: &Window) {
    let (_, banner) = window.protection_words();
    let reason = crate::text::app(usbguard_gui_core::text::pages::app::Fixed::CustomNoProtected);
    assert!(banner.is_some_and(|banner| banner.ends_with(&reason)));
}

/// The state is named on the button at all times and explained by the banner while it is not Protected; the choices
/// follow what the session offers, and Locked and Paused ask first.
fn protection(window: &Window) {
    // not connected: named so, nothing offered, no banner
    window.handle(&Event::Protection(ProtectionView::default()));
    let (name, banner) = window.protection_words();
    assert_ne!(name, "");
    assert_eq!(banner, None);
    assert_eq!(window.protection_choices(), [(false, false); 3]);

    let view = |shown| ProtectionView {
        shown: Some(shown),
        helper: true,
        baseline_guarded: true,
        can_pause: true,
        ..ProtectionView::default()
    };
    window.handle(&Event::Protection(view(Protection::Protected)));
    let (protected, banner) = window.protection_words();
    assert_ne!(protected, name);
    assert_eq!(banner, None);
    assert_eq!(
        window.protection_choices(),
        [(true, true), (true, false), (true, false)]
    );

    for shown in [Protection::Locked, Protection::Custom] {
        window.handle(&Event::Protection(view(shown)));
        let (words, banner) = window.protection_words();
        assert_ne!(words, protected, "{shown:?}");
        assert!(banner.is_some_and(|banner| !banner.is_empty()), "{shown:?}");
    }
    // Custom offers no Paused, and Protected only with a baseline that blocks unknown devices
    let mut custom = view(Protection::Custom);
    custom.baseline_guarded = false;
    window.handle(&Event::Protection(custom.clone()));
    reason_in_banner(window);
    assert_eq!(
        window.protection_choices(),
        [(false, false), (true, false), (false, false)]
    );

    // Paused: the time left the session gives, on the button and in the banner
    let mut paused = view(Protection::Paused);
    paused.paused_left = Some(600);
    paused.paused_until = Some(1_700_000_600);
    window.handle(&Event::Protection(paused.clone()));
    let (words, banner) = window.protection_words();
    assert!(words.contains("10"), "{words}");
    assert!(banner.is_some_and(|banner| banner.contains("10")));
    assert_eq!(
        window.protection_choices(),
        [(true, false), (true, false), (false, true)]
    );
    // the Helper could not end it: an error, never Protected
    paused.end_failed = true;
    window.handle(&Event::Protection(paused));
    let (failed, banner) = window.protection_words();
    assert_ne!(failed, words);
    assert_ne!(failed, protected);
    assert!(banner.is_some());

    // Locked that would leave no keyboard asks first; so does Paused, for how long
    window.handle(&Event::Protected {
        wanted: Wanted::Locked,
        outcome: protection::Outcome::NeedsConfirmation {
            lockout: Lockout {
                certainty: Certainty::Certain,
                when: When::Now,
                devices: vec![],
            },
            names: vec!["Receiver".into()],
        },
    });
    assert!(window.visible_dialog().is_none(), "the question follows");
    window.handle(&Event::Asked {
        asking: Asking::Lock,
        serial: 1,
        question: usbguard_gui_core::text::Message::lock_lockout(&["Receiver".into()]),
    });
    let dialog = window.visible_dialog().expect("the warning before Locked");
    dialog.force_close();
    // why nothing changed is told as core says: a refused prompt in passing, a failure until dismissed
    window.told();
    for (outcome, stays) in [
        (protection::Outcome::Done, None),
        (protection::Outcome::Busy, Some(false)),
        (
            protection::Outcome::Failed(Error::NotAuthorized),
            Some(false),
        ),
        (protection::Outcome::Failed(Error::NotRunning), Some(true)),
        (protection::Outcome::NoHelper, Some(true)),
    ] {
        window.handle(&Event::Protected {
            wanted: Wanted::Locked,
            outcome: outcome.clone(),
        });
        let told = window.told();
        assert_eq!(
            told.iter().map(|(_, stays)| *stays).collect::<Vec<_>>(),
            stays.into_iter().collect::<Vec<_>>(),
            "{outcome:?}"
        );
        assert!(
            told.iter().all(|(words, _)| !words.is_empty()),
            "{outcome:?}"
        );
    }
    window.handle(&Event::Protection(view(Protection::Protected)));
    window.choose_protection(Wanted::Paused);
    let dialog = window.visible_dialog().expect("how long to pause");
    dialog.force_close();
}

fn rule(id: u32, name: &str, reach: Reach) -> rules_view::Row {
    rules_view::Row {
        id: RuleId(id),
        text: format!("allow name \"{name}\""),
        raw: format!("allow name \"{name}\""),
        target: Some(Target::Allow),
        name: name.into(),
        vendor: String::new(),
        product: String::new(),
        device_id: String::new(),
        reach,
        port: "1-2".into(),
        kinds: vec![Kind::Keyboard],
        conditional: true,
        comment: String::new(),
        problem: String::new(),
    }
}

/// The Rules page plays the listings in order, says why there is no list, and asks before a delete that may lock out.
fn rules(window: &Window) {
    let page = window.pages().rules;
    // the window is not connected since the Devices test
    assert_eq!(page.open_state().0, "status");
    window.handle(&Event::Connection(State::Connected { devices: vec![] }));
    assert_eq!(page.open_state().0, "status", "loading");

    let keyboard = rule(1, "Keyboard", Reach::AnyOfModel);
    let every = rule(2, "", Reach::EveryDevice);
    window.handle(&Event::Rules(Rules::Listed {
        lines: vec![],
        rows: vec![keyboard.clone(), every.clone()],
        changes: None,
    }));
    assert_eq!(page.open_state().0, "list");
    let titles = page.titles();
    assert_eq!(titles[0], "Keyboard");
    assert_ne!(titles[1], "");
    // the decision and the facts line come finished from core
    let lines = page.lines();
    assert_eq!(
        lines[0].0,
        crate::text::row(&usbguard_gui_core::text::RowText::rule_decision(&keyboard))
    );
    assert_eq!(
        Some(lines[0].1.clone()),
        usbguard_gui_core::text::Message::rule_details(&keyboard)
            .map(|details| crate::text::plain(&details))
    );
    assert!(lines[0].1.contains("1-2"), "{lines:?}");
    let mouse = rule(3, "Mouse", Reach::AnyOfModel);
    window.handle(&Event::Rules(Rules::Listed {
        lines: vec![],
        rows: vec![mouse.clone(), every.clone()],
        changes: Some(vec![Change::Remove(0), Change::Insert(0)]),
    }));
    assert_eq!(page.titles()[0], "Mouse");

    window.handle(&Event::Rules(Rules::Failed(Error::NotAuthorized)));
    assert!(
        page.open_state().2,
        "a failed listing says so, over the rows before"
    );
    assert_eq!(page.titles().len(), 2);
    // the session says what the page offers while requests wait: the page binds it
    let deletes = || -> Vec<bool> { page.lines().iter().map(|line| line.2).collect() };
    assert_eq!(deletes(), [true, true]);
    window.handle(&Event::RulesBusy(RulesOffer::of(true, false)));
    assert!(page.open_state().1);
    assert_eq!(deletes(), [false, false]);
    window.handle(&Event::RulesBusy(RulesOffer::of(false, true)));
    assert!(!page.open_state().1, "a device's prompt is not the page's");
    assert_eq!(deletes(), [false, false]);
    window.handle(&Event::RulesBusy(RulesOffer::default()));
    assert_eq!(deletes(), [true, true]);

    window.handle(&Event::RuleRemoved {
        removal: Removal {
            ticket: 1,
            id: RuleId(3),
            text: mouse.text.clone(),
            confirmed: false,
        },
        outcome: RemoveOutcome::NeedsConfirmation {
            lockout: Lockout {
                certainty: Certainty::Certain,
                when: When::Now,
                devices: vec![],
            },
            names: vec!["Mouse".into()],
        },
        label: "Mouse".into(),
    });
    assert!(!page.open_state().3, "the session's question follows");
    window.handle(&Event::Asked {
        asking: Asking::Delete,
        serial: 1,
        question: usbguard_gui_core::text::Message::delete_lockout(
            Certainty::Certain,
            usbguard_gui_core::text::RowText::Own("Mouse".into()),
            &["Mouse".into()],
        ),
    });
    assert!(page.open_state().3);
    // the rule is gone since: the session withdraws the warning
    window.handle(&Event::Rules(Rules::Listed {
        lines: vec![],
        rows: vec![every],
        changes: Some(vec![Change::Remove(0)]),
    }));
    window.handle(&Event::Withdrawn(Asking::Delete));
    assert!(!page.open_state().3);
    window.handle(&Event::Rules(Rules::Listed {
        lines: vec![],
        rows: vec![],
        changes: Some(vec![Change::Remove(0)]),
    }));
    assert_eq!(page.open_state().0, "status", "no rules");
    window.handle(&Event::Rules(Rules::Cleared));
    window.handle(&Event::Connection(State::NotRunning));
    assert_eq!(page.open_state().0, "status");
}

/// An unfinished change shows over every section, with both ways out, and asks about a lock-out only once the
/// session's answer names one.
fn interrupted(window: &Window) {
    let page = window.pages().interrupted;
    window.choose(4);
    window.handle(&Event::Guide(Guide::Interrupted));
    assert_eq!(window.page().0, "interrupted", "over Activity too");
    window.handle(&Event::FirstRun(FirstRunEvent::Checked {
        answer: Answer::done(None),
        interrupted: Some(Interrupted {
            old: 3,
            target: 5,
            live: Live::Mixed,
            restore: Choice {
                prompts: 1,
                lockout: None,
            },
            finish: Choice {
                prompts: 2,
                lockout: Some(vec!["Keyboard".into()]),
            },
        }),
    }));
    let (heading, ways, open) = page.open_state();
    assert_ne!(heading, "");
    assert!(ways);
    assert!(!open);
    // the way that may lock out is sent as chosen: the page asks nothing by itself
    page.choose(false);
    assert!(!page.open_state().2);
    window.handle(&Event::FirstRun(FirstRunEvent::Settled {
        answer: Answer::failed(Problem::Lockout, None),
    }));
    assert!(!page.open_state().2, "the session's question follows");
    window.handle(&Event::Asked {
        asking: Asking::Settle,
        serial: 1,
        question: usbguard_gui_core::text::Message::settle_lockout(false, &["Keyboard".into()]),
    });
    assert!(page.open_state().2);
    window.handle(&Event::FirstRun(FirstRunEvent::Checked {
        answer: Answer::failed(
            Problem::Journal,
            Some(usbguard_gui_core::text::Message::PauseExplained),
        ),
        interrupted: None,
    }));
    let (unreadable, ways, _) = page.open_state();
    assert_ne!(unreadable, heading);
    assert!(!ways);
    window.handle(&Event::Guide(Guide::None));
    assert_eq!(window.page().0, "activity");
}

/// The first run's page lists the devices with the ones core ticks, shows what the choice would write, and refuses
/// a choice that would leave no keyboard or mouse.
fn generate(window: &Window) {
    let page = window.pages().generate;
    window.choose(0);
    window.handle(&Event::Guide(Guide::Generate));
    assert_eq!(window.page().0, "generate");
    let candidate = |handle, name: &str, external, required| Candidate {
        row: row(handle, name, DeviceTarget::Block),
        external,
        storage: false,
        required,
        rule: format!("allow name \"{name}\""),
    };
    window.handle(&Event::FirstRun(FirstRunEvent::Loaded {
        answer: Answer::done(None),
        candidates: vec![
            (candidate(1, "Hub", false, true), true),
            (candidate(2, "Keyboard", false, false), true),
            (candidate(3, "", true, false), false),
        ],
    }));
    let (rows, apply, _) = page.open_state();
    assert_eq!(
        rows,
        [
            ("Hub".to_owned(), true),
            ("Keyboard".to_owned(), true),
            ("046d:c52b".to_owned(), false)
        ]
    );
    assert!(!apply, "nothing reviewed yet");
    window.handle(&Event::FirstRun(FirstRunEvent::Reviewed {
        answer: Answer::done(None),
        review: Some(Review {
            rules: vec!["allow name \"Hub\"".into()],
            prompts: 1,
            lockout: Some(vec!["Keyboard".into()]),
        }),
    }));
    let (_, apply, lockout) = page.open_state();
    assert!(!apply);
    assert!(lockout);
    window.handle(&Event::FirstRun(FirstRunEvent::Reviewed {
        answer: Answer::done(None),
        review: Some(Review {
            rules: vec![
                "allow name \"Hub\"".into(),
                "allow name \"Keyboard\"".into(),
            ],
            prompts: 1,
            lockout: None,
        }),
    }));
    let (_, apply, lockout) = page.open_state();
    assert!(apply);
    assert!(!lockout);
    page.set_ticked(2, true);
    assert!(page.open_state().0[2].1);
    window.handle(&Event::FirstRun(FirstRunEvent::Busy(Work::Busy)));
    assert!(!page.open_state().1, "no Apply while a job runs");
    window.handle(&Event::FirstRun(FirstRunEvent::Busy(Work::Idle)));

    window.choose(4);
    assert_eq!(
        window.page().0,
        "activity",
        "Activity stays open beside the first run"
    );
    window.handle(&Event::Guide(Guide::None));
}

/// Settings shows the session's values, offers Start in the background only with autostart and the screen lock only
/// with the helper, and says when the file is not used.
fn port(id: &str, via: &str, device: Option<&str>) -> ports::Port {
    ports::Port {
        id: ports::PortId::from_string(id.into()),
        controller: "pci0000:00/0000:00:14.0".into(),
        connect_type: ports::ConnectType::Hotplug,
        location: None,
        halves: vec![ports::Half {
            via_port: via.into(),
            super_speed: false,
            device: device.map(|name| ports::Device {
                vendor: 1,
                product: 2,
                name: name.into(),
                hub: false,
            }),
        }],
        parent: None,
        behind_removable_hub: false,
    }
}

fn port_entry(port: ports::Port, side: Option<ports::Side>) -> ports::Entry {
    let devices = port
        .devices()
        .map(|device| ports::Plugged {
            handle: Some(7),
            label: device.name.clone(),
            state: Some(DeviceTarget::Block),
            unreadable: false,
        })
        .collect::<Vec<_>>();
    ports::Entry {
        status: if devices.is_empty() {
            ports::Status::Empty
        } else {
            ports::Status::Blocked
        },
        devices,
        port,
        correction: ports::Correction::default(),
        firmware_side: side,
    }
}

fn ports(window: &Window) {
    use usbguard_gui_core::devices::UsbIds;
    use usbguard_gui_core::ports::templates::{Applied, Shape};
    use usbguard_gui_session::{ActiveView, PortDetail, PortsView, PresetsEvent, RuleId, RuleLine};
    let page = window.pages().ports;
    // nothing read yet: no ports
    assert_eq!(page.state().0, "none");

    let left = port_entry(port("a-1", "1-1", Some("Stick")), Some(ports::Side::Left));
    let other = port_entry(port("a-2", "1-2", None), None);
    let outline = ports::Outline {
        sides: vec![(ports::Side::Left, vec![left.clone()])],
        unplaced: vec![other.clone()],
        docked: vec![],
        tree: vec![
            ports::Line::Controller("0000:00:14.0".into()),
            ports::Line::Port {
                depth: 1,
                entry: left,
            },
            ports::Line::Port {
                depth: 1,
                entry: other,
            },
        ],
        hidden: 0,
    };
    window.handle(&Event::Ports(PortsView {
        outline: outline.clone(),
        ..PortsView::default()
    }));
    let (shown, sides, rows, outline_shown) = page.state();
    assert_eq!(shown, "ports");
    assert_eq!(sides, [0, 1, 0, 0], "the placed port on its side");
    assert_eq!(rows, 1, "the port the outline cannot place, in a list");
    assert!(outline_shown);

    // the tree in place of the outline, and back
    page.toggle_tree();
    assert!(!page.state().3);
    page.toggle_tree();
    assert!(page.state().3);

    // the port dialog: no active preset to write a template into, and no rule names the port
    assert!(page.open_for_test("a-1"));
    let (template, rules) = page.dialog_says().expect("the dialog is open");
    assert_eq!(template.len(), 1, "only that there is no active preset");
    assert_eq!(rules.len(), 1, "only that no rule names the port");
    // the session's view says the rest: the active preset, the port's template in it and the rules that name
    // the port. The page keeps nothing of the Presets or the Rules page for it (#344)
    let named = usbguard_gui_core::rules_view::rows(
        &[RuleLine {
            id: RuleId(4),
            text: "block via-port \"1-1\"".into(),
            rule: usbguard_gui_core::rule::parse_rule("block via-port \"1-1\""),
        }],
        &UsbIds::default(),
    );
    let applied = Applied {
        template: Shape::Block,
        kind: None,
        devices: 0,
        stale: false,
    };
    window.handle(&Event::Ports(PortsView {
        outline: outline.clone(),
        preset: Some("Home".into()),
        details: vec![PortDetail {
            port: ports::PortId::from_string("a-1".into()),
            template: Some(applied.clone()),
            rules: named.clone(),
        }],
        ..PortsView::default()
    }));
    let (template, rules) = page.dialog_says().expect("the dialog stays open");
    assert_eq!(
        template[0],
        crate::text::plain(&usbguard_gui_core::text::Message::template_sentence(
            &applied
        ))
    );
    assert!(
        template.last().is_some_and(|said| said.contains("Home")),
        "the preset the template is written into: {template:?}"
    );
    assert_eq!(rules.len(), 1);
    assert!(rules[0].contains(named[0].line_label()), "{rules:?}");
    // an event of the presets changes nothing the port dialog says
    window.handle(&Event::Presets(PresetsEvent::Active(ActiveView {
        id: None,
        name: String::new(),
        status: usbguard_gui_core::active::Status::None,
        busy: false,
    })));
    assert_eq!(page.dialog_says().map(|said| said.0), Some(template));
    window.handle(&Event::Busy(true));
    window.handle(&Event::Busy(false));
    assert!(
        !page.open_for_test("gone"),
        "no dialog for a port that is gone"
    );

    // the ports read again without the port: its dialog closes
    assert!(page.open_for_test("a-2"));
    window.handle(&Event::Ports(PortsView {
        problem: Some("disk full".into()),
        ..PortsView::default()
    }));
    assert_eq!(page.state().0, "none");
}

/// A device in a port's dialog has Allow, Block and Allow always, and no Allow always when this app cannot read it:
/// what its row offers is core's.
fn port_devices(window: &Window) {
    use usbguard_gui_session::PortsView;
    let page = window.pages().ports;
    let shown = |unreadable: bool| {
        let mut entry = port_entry(port("a-1", "1-1", Some("Stick")), None);
        for device in &mut entry.devices {
            device.unreadable = unreadable;
        }
        Event::Ports(PortsView {
            outline: ports::Outline {
                sides: vec![],
                unplaced: vec![entry.clone()],
                docked: vec![],
                tree: vec![ports::Line::Port { depth: 1, entry }],
                hidden: 0,
            },
            ..PortsView::default()
        })
    };
    window.handle(&shown(false));
    assert!(page.open_for_test("a-1"));
    assert_eq!(page.dialog_offers(), Some(vec![3]));
    window.handle(&shown(true));
    assert_eq!(page.dialog_offers(), Some(vec![2]), "no Allow always");
    window.handle(&Event::Ports(PortsView::default()));
}

/// The Presets page lists the presets with what each holds, says when they are not protected, offers Apply as core
/// decides, keeps it shut while Paused, and opens a preset's rules and text.
fn presets(window: &Window) {
    use usbguard_gui_core::active::Status;
    use usbguard_gui_core::presets::{ApplyFacts, Preset, Presets, Saved};
    use usbguard_gui_session::{PresetsEvent, PresetsStanding, PresetsView, StoreState};
    let page = window.pages().presets;
    window.choose(2);
    assert_eq!(window.page().0, "presets");
    let (rows, _, unprotected, _, empty) = page.state();
    assert_eq!(rows.len(), 0);
    assert!(empty, "no presets: the page that says so");
    assert!(!unprotected);

    // two saved presets read through the Helper, one with a broad rule, shown against what the session knows:
    // connected and Protected, Home the active preset the rules moved away from, Travel imported and not applied
    let saved = Saved {
        presets: vec![
            Preset::from_text(
                "home",
                "Home",
                "allow id 046d:c52b name \"Receiver\"\nallow\n",
            ),
            Preset::from_text("travel", "Travel", "block id 1234:5678\n"),
        ],
        damaged: vec![],
    };
    let presets = Presets::open_with(None, Some(saved), None);
    let standing = PresetsStanding {
        facts: ApplyFacts {
            connected: true,
            protection: Some(Protection::Protected),
            busy: false,
            active_id: "home".into(),
            active_status: Status::Modified,
        },
        active_name: "Home".into(),
        unreviewed: vec!["travel".into()],
        ..PresetsStanding::default()
    };
    let shown = |standing: &PresetsStanding| {
        Event::Presets(PresetsEvent::Library(PresetsView::against(
            presets.clone(),
            StoreState::Known,
            standing,
        )))
    };
    window.handle(&shown(&standing));
    let (rows, banners, unprotected, notices, empty) = page.state();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].0, "Home");
    assert!(rows[0].1.contains('2'), "{}", rows[0].1);
    assert_ne!(rows[0].1, rows[1].1);
    assert!(!empty);
    assert!(!unprotected, "the Helper keeps them");
    assert!(banners[2], "no presets directory: said so");
    assert_eq!(notices, 1, "the active preset is modified");
    assert!(rows[1].1.contains("Not reviewed"), "{}", rows[1].1);
    assert!(page.apply_enabled("travel"));
    // the page shows what the session says and keeps nothing to work it out from: Paused shuts Apply only
    // once the session's view says so
    window.handle(&Event::Protection(ProtectionView {
        shown: Some(Protection::Paused),
        ..ProtectionView::default()
    }));
    assert!(page.apply_enabled("travel"));
    let mut paused = standing.clone();
    paused.facts.protection = Some(Protection::Paused);
    window.handle(&shown(&paused));
    assert!(!page.apply_enabled("travel"), "refused while Paused");
    // the broad rules of a preset just imported are one more notice, for as long as the session sends them
    let imported = PresetsStanding {
        imported_broad: presets.get("home").map_or_default(Preset::broad_rules),
        ..standing.clone()
    };
    window.handle(&shown(&imported));
    assert_eq!(page.state().3, 2);
    window.handle(&shown(&standing));
    assert_eq!(page.state().3, 1);

    // without the Helper: the notice that they are not protected
    let files = Presets::open(None);
    window.handle(&Event::Presets(PresetsEvent::Library(PresetsView::new(
        files,
        StoreState::Unreadable("denied".into()),
    ))));
    let (rows, banners, _, _, empty) = page.state();
    assert!(rows.is_empty() && empty);
    assert!(banners[1], "the saved presets could not be read");
}

/// A preset's rules and its text, in the editor over the Presets page.
fn preset_editor(window: &Window) {
    use usbguard_gui_core::editor::Edit;
    use usbguard_gui_core::presets::{Preset, Presets, Saved};
    use usbguard_gui_session::{EditChange, PresetsEvent, PresetsView, StoreState};
    let page = window.pages().presets;
    let saved = Saved {
        presets: vec![Preset::from_text(
            "home",
            "Home",
            "allow id 046d:c52b name \"Receiver\"\n",
        )],
        damaged: vec![],
    };
    window.handle(&Event::Presets(PresetsEvent::Library(PresetsView::new(
        Presets::open_with(None, Some(saved), None),
        StoreState::Known,
    ))));
    page.open_editor("home", false);
    let editor = page.editor().expect("the editor");
    let (rules, text) = editor.state();
    let (title, titles) = rules.expect("the rules");
    assert!(title.contains("Home"), "{title}");
    assert_eq!(titles, ["Receiver"]);
    assert_eq!(text, None);
    // Change to builds core's edit: the menu names a target by its keyword, and no other word is one
    assert_eq!(editor.waiting(), None);
    for refused in ["nonsense", "match", "device"] {
        editor.choose_target(0, refused);
        assert_eq!(editor.waiting(), None, "{refused}");
    }
    editor.choose_target(0, "block");
    assert_eq!(
        editor.waiting(),
        Some(EditChange::Rule(Edit::SetTarget {
            at: 0,
            target: Target::Block,
        }))
    );
    page.open_editor("home", true);
    assert_eq!(editor.state().1, Some(false));
    // Ctrl+S is the dialog's own shortcut, to its own action (a window accelerator would not find the action)
    let (trigger, action, tip) = editor.save_shortcut().expect("the text dialog's shortcut");
    assert_eq!(
        (trigger.as_str(), action.as_str()),
        ("<Control>s", "text.save")
    );
    assert!(tip.contains("Ctrl+S"), "{tip}");
    editor.type_text("allow id nonsense here");
    assert_eq!(editor.state().1, Some(true), "the error is shown");
    editor.close();
    window.handle(&Event::Protection(ProtectionView::default()));
    window.handle(&Event::Connection(State::NotRunning));
}

fn settings() {
    use usbguard_gui_core::store::{Problem, Settings};
    use usbguard_gui_session::SettingsView;
    let view = SettingsView {
        settings: Settings {
            autostart: false,
            lock_on_screen_lock: true,
            ..Settings::default()
        },
        problem: None,
        path: None,
        screen_lock_available: false,
        helper_keeps_state: true,
        lock_offered: false,
        lock_out: vec![],
    };
    let dialog = crate::settings::SettingsDialog::new(&view);
    let (rows, screen_lock, (problem, _)) = dialog.state();
    assert!(!rows[0].0);
    assert!(!rows[1].1, "no background start without autostart");
    assert_eq!(rows[2], (true, true), "a lock on can still be turned off");
    assert!(!screen_lock);
    assert!(!problem);
    // the Helper came: the session offers the option, and says what it would stop
    let mut offered = view;
    offered.lock_offered = true;
    dialog.show(&offered);
    assert!(dialog.state().1);
    assert!(!dialog.state().2.1, "nothing to warn of");
    offered.lock_out = vec!["Keyboard".into()];
    dialog.show(&offered);
    assert!(dialog.state().2.1);

    let mut newer = offered;
    newer.settings.lock_on_screen_lock = false;
    newer.problem = Some(Problem::Newer(9));
    dialog.show(&newer);
    let (rows, _, (problem, _)) = dialog.state();
    assert_eq!(rows[2], (false, false), "unavailable here");
    assert!(problem);
}
