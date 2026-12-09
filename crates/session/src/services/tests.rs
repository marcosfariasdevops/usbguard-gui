//! The services through the session with no toolkit, against the fake daemon, a fake Helper and a
//! store kept in memory (#233): a job of each service, and the session without the Helper.

use std::future::{Future, ready};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

use usbguard_gui_core::active::Status;
use usbguard_gui_core::apply::{Journal, Store};
use usbguard_gui_core::connection::fake::FakeBus;
use usbguard_gui_core::daemon::{
    Call, Daemon, Error, Failure as CallFailure, FakeDaemon, PluggedDevice, Position,
};
use usbguard_gui_core::devices::UsbIds;
use usbguard_gui_core::editor::{Action, Edit};
use usbguard_gui_core::first_run::Work;
use usbguard_gui_core::ports::templates::Choice;
use usbguard_gui_core::presets::{Busy, StoreError};
use usbguard_gui_core::protect::HelperState;
use usbguard_gui_core::rule::{Rule, Target, parse_rule};
use usbguard_gui_core::store::{File, State};
use usbguard_gui_core::text::{Message, Question, RowText, Tone};

use super::{
    ActiveView, Answer, EditChange, EditRequest, FirstRunEvent, Guide, PresetAction, PresetsEvent,
    PresetsView, Problem, ServiceParts, StoreState,
};
use crate::fake::FakeStore;
use crate::{Asking, Changes, Clock, Event, HelperLink, Job, Parts, Rules, Section, Session};

/// How long a test waits for what it awaits: a guard against a hang, never the rule under test.
const WAIT: Duration = Duration::from_secs(60);

fn rule(text: &str) -> Rule {
    parse_rule(text).unwrap_or_else(|e| panic!("{text}: {e}"))
}

/// `ReadState` over the fake Helper's hold; no `StateChanged`: the session reads it when it asks.
/// The ids `SetActivePreset` named are kept, in order. A read waits while the gate is shut.
struct FakeLink(FakeBus, Arc<Mutex<Vec<String>>>, Arc<Gate>);

/// What holds the Helper's answers back until a test opens it.
#[derive(Default)]
struct Gate {
    shut: Mutex<bool>,
    opened: Condvar,
}

impl Gate {
    fn open(&self) {
        *self.shut.lock().unwrap_or_else(PoisonError::into_inner) = false;
        self.opened.notify_all();
    }

    fn pass(&self) {
        let mut shut = self.shut.lock().unwrap_or_else(PoisonError::into_inner);
        while *shut {
            shut = self
                .opened
                .wait(shut)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }
}

impl HelperLink for FakeLink {
    fn read(&self) -> impl Future<Output = Result<HelperState, Error>> {
        self.2.pass();
        ready(if self.0.bus().helper.is_none() {
            Err(Error::Other("no helper".to_owned()))
        } else {
            Ok(self
                .0
                .held
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .state
                .clone())
        })
    }

    fn settle(&self) -> impl Future<Output = Result<(), Error>> {
        ready(Ok(()))
    }

    fn set_active_preset(&self, id: &str) -> impl Future<Output = Result<(), Error>> {
        let mut held = self.0.held.lock().unwrap_or_else(PoisonError::into_inner);
        held.state.active_preset = Some(id.to_owned());
        self.1
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(id.to_owned());
        ready(Ok(()))
    }

    fn changes(&self) -> impl Future<Output = Result<Changes, Error>> {
        ready(Ok::<Changes, Error>(Box::pin(
            futures_util::stream::pending(),
        )))
    }
}

struct Fixed;

impl Clock for Fixed {
    fn now(&self) -> u64 {
        1_800_000_000
    }
}

/// A directory of its own for each test, removed at the end.
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "usbguard-gui-services-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn journal(&self) -> Store {
        Store::at(self.0.join("state"))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Where the jobs of the services wait for a test to let them through: open, or closed with the number of
/// jobs it lets through yet.
#[derive(Default)]
struct JobGate(Mutex<Option<usize>>, Condvar);

impl JobGate {
    fn closed() -> Self {
        Self(Mutex::new(Some(0)), Condvar::new())
    }

    /// A job comes to the gate: it goes on at once when the gate is open, else once it is let through.
    fn pass(&self) {
        let mut left = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        while *left == Some(0) {
            left = self.1.wait(left).unwrap_or_else(PoisonError::into_inner);
        }
        if let Some(left) = left.as_mut() {
            *left -= 1;
        }
    }

    /// Lets one job through.
    fn permit(&self) {
        if let Some(left) = self
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_mut()
        {
            *left += 1;
        }
        self.1.notify_all();
    }

    fn open(&self) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = None;
        self.1.notify_all();
    }
}

/// A frontend with no toolkit: it runs what the session hands its UI thread and keeps the events.
struct Frontend {
    bus: FakeBus,
    session: Session,
    jobs: Receiver<Job>,
    events: Receiver<Event>,
    seen: Vec<Event>,
    since: usize,
    /// The ids the session named to the Helper with `SetActivePreset`.
    named: Arc<Mutex<Vec<String>>>,
    _dir: TempDir,
}

impl Frontend {
    fn start(bus: &FakeBus, store: Arc<FakeStore>, dir: TempDir) -> Self {
        Self::start_with(
            bus,
            store,
            dir,
            &Arc::new(Gate::default()),
            Arc::new(JobGate::default()),
        )
    }

    /// As [`Self::start`], with the Helper's answers behind `gate`.
    fn start_behind(bus: &FakeBus, store: Arc<FakeStore>, dir: TempDir, gate: &Arc<Gate>) -> Self {
        Self::start_with(bus, store, dir, gate, Arc::new(JobGate::default()))
    }

    /// As [`Self::start`]; every job of a service waits at `jobs`, as it would for a slow daemon.
    fn start_gated(bus: &FakeBus, store: Arc<FakeStore>, dir: TempDir, jobs: Arc<JobGate>) -> Self {
        Self::start_with(bus, store, dir, &Arc::new(Gate::default()), jobs)
    }

    fn start_with(
        bus: &FakeBus,
        store: Arc<FakeStore>,
        dir: TempDir,
        gate: &Arc<Gate>,
        job_gate: Arc<JobGate>,
    ) -> Self {
        let (jobs_in, jobs) = channel::<Job>();
        let (events_in, events) = channel();
        let jobs_bus = bus.clone();
        let named = Arc::new(Mutex::new(Vec::new()));
        let parts = Parts {
            connector: bus.clone(),
            helper: FakeLink(bus.clone(), Arc::clone(&named), Arc::clone(gate)),
            clock: Box::new(Fixed),
            usb_ids: UsbIds::default,
            sys: "/nonexistent".into(),
            ports_file: None,
            activity_file: None,
            settings_file: None,
            desktop: crate::desktop::Desktop::default(),
            launch: crate::Launch::default(),
            icon_wait: crate::ICON_WAIT,
            action_wait: crate::ACTION_WAIT,
            tick: Duration::from_millis(10),
            listing_every: Duration::from_secs(3600),
            services: ServiceParts {
                bus: Box::new(move || {
                    job_gate.pass();
                    jobs_bus.clone()
                }),
                store,
                presets_dir: Some(dir.0.join("presets")),
                state_file: Some(dir.0.join("state.toml")),
                journal: Some(dir.journal()),
            },
        };
        let session = Session::start(
            parts,
            move |job| jobs_in.send(job).unwrap(),
            move |event| events_in.send(event).unwrap(),
        );
        Self {
            bus: bus.clone(),
            session,
            jobs,
            events,
            seen: Vec::new(),
            since: 0,
            named,
            _dir: dir,
        }
    }

    /// Waits until the Helper is known, as it is to a user who has the window open.
    fn helper_known(&mut self) {
        if !self
            .seen
            .iter()
            .any(|event| matches!(event, Event::Helper(Some(_))))
        {
            self.until("the Helper", |event| {
                matches!(event, Event::Helper(Some(_))).then_some(())
            });
        }
    }

    fn mark(&mut self) {
        self.since = self.seen.len();
    }

    /// The first event since the last [`Self::mark`] that `wanted` takes, running the UI thread
    /// until one arrives.
    fn until<T>(&mut self, what: &str, wanted: impl Fn(&Event) -> Option<T>) -> T {
        if let Some(found) = self.seen[self.since..].iter().find_map(&wanted) {
            return found;
        }
        let end = Instant::now() + WAIT;
        loop {
            let left = end.saturating_duration_since(Instant::now());
            let Ok(job) = self.jobs.recv_timeout(left) else {
                panic!("no {what} within {WAIT:?}; seen: {:#?}", self.seen);
            };
            job();
            while let Ok(event) = self.events.try_recv() {
                let found = wanted(&event);
                self.seen.push(event);
                if let Some(found) = found {
                    return found;
                }
            }
        }
    }

    /// Runs the UI thread for `time`.
    fn run_for(&mut self, time: Duration) {
        let end = Instant::now() + time;
        while let Ok(job) = self
            .jobs
            .recv_timeout(end.saturating_duration_since(Instant::now()))
        {
            job();
            while let Ok(event) = self.events.try_recv() {
                self.seen.push(event);
            }
        }
    }

    fn library(&mut self, what: &str, wanted: impl Fn(&PresetsView) -> bool) -> PresetsView {
        self.until(what, |event| match event {
            Event::Presets(PresetsEvent::Library(view)) if wanted(view) => Some(view.clone()),
            _ => None,
        })
    }

    fn active(&mut self, what: &str, wanted: impl Fn(&ActiveView) -> bool) -> ActiveView {
        self.until(what, |event| match event {
            Event::Presets(PresetsEvent::Active(view)) if wanted(view) => Some(view.clone()),
            _ => None,
        })
    }

    fn done(&mut self, action: PresetAction) -> (String, Answer) {
        self.until(&format!("{action:?}"), |event| match event {
            Event::Presets(PresetsEvent::Done {
                action: done,
                id,
                answer,
            }) if *done == action => Some((id.clone(), answer.clone())),
            _ => None,
        })
    }

    fn applied(&mut self) -> Answer {
        self.until("the apply's end", |event| match event {
            Event::Presets(PresetsEvent::Applied { answer, .. }) => Some(answer.clone()),
            _ => None,
        })
    }

    fn edited(&mut self, tag: u64) -> Answer {
        self.until("the edit's end", |event| match event {
            Event::Presets(PresetsEvent::Edited {
                tag: done, answer, ..
            }) if *done == tag => Some(answer.clone()),
            _ => None,
        })
    }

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

    fn guide(&mut self, guide: Guide) {
        self.until(&format!("{guide:?}"), |event| {
            (*event == Event::Guide(guide)).then_some(())
        });
    }

    fn live_rules(&self) -> Vec<String> {
        futures_executor::block_on(self.bus.fake.list_rules(None))
            .unwrap()
            .iter()
            .map(|line| line.rule.to_string())
            .collect()
    }
}

impl Drop for Frontend {
    fn drop(&mut self) {
        self.session.stop();
    }
}

/// A bus whose daemon allows the one keyboard by a rule, with the Helper when `helper`.
fn bus_with_keyboard(helper: bool) -> FakeBus {
    let daemon = FakeDaemon::new().with_rule_file(vec![rule("allow id 046d:c31c")]);
    let bus = FakeBus::new(true, true).with_fake(daemon);
    bus.bus().helper = helper.then_some(true);
    let _keyboard = bus
        .fake
        .plug(PluggedDevice::new(0x046d, 0xc31c, "Keyboard"));
    bus
}

#[test]
fn applying_a_preset_that_locks_out_the_keyboard_waits_for_the_confirmation() {
    let bus = bus_with_keyboard(true);
    let store = Arc::new(FakeStore::with(&[(
        "saved-stick",
        "Stick only",
        "allow id 0781:5567\n",
    )]));
    let mut ui = Frontend::start(&bus, store, TempDir::new());
    ui.library("the saved presets, with Apply", |view| {
        view.can_apply && view.presets.is_saved("saved-stick")
    });

    ui.mark();
    ui.session.apply_preset("saved-stick".to_owned());
    let answer = ui.applied();
    assert_eq!(answer.problem, Some(Problem::Lockout));
    assert_eq!(
        ui.live_rules(),
        ["allow id 046d:c31c"],
        "nothing was written"
    );
    // the session reviews the preset again by itself: the question is asked from that review
    let (id, review) = ui.until("the review that follows", |event| match event {
        Event::Presets(PresetsEvent::Reviewed {
            id,
            review: Some(review),
            ..
        }) => Some((id.clone(), review.clone())),
        _ => None,
    });
    assert_eq!(id, "saved-stick");
    let names = review.lockout.expect("the keyboard would stop working");
    assert_eq!(names.len(), 1, "{names:?}");
    // Apply's question follows the review, finished, and the session holds the apply for the answer
    let (serial, question) = ui.asked(Asking::Apply);
    assert_eq!(
        question,
        Message::apply_question("Stick only".to_owned(), review.prompts, true)
    );
    ui.run_for(Duration::from_millis(200));
    assert!(
        ui.named.lock().unwrap().is_empty(),
        "a refused apply names no preset"
    );

    ui.mark();
    ui.session.answer(Asking::Apply, serial, true);
    let answer = ui.applied();
    assert!(answer.is_done(), "{answer:?}");
    assert_eq!(
        answer.message,
        Some(Message::Applied {
            preset: "Stick only".to_owned()
        })
    );
    assert_eq!(ui.live_rules(), ["allow id 0781:5567"]);
    // the Helper made it the active preset, and the session read that back
    let active = ui.active("the preset active", |view| {
        view.id.as_deref() == Some("saved-stick") && view.status == Status::Active
    });
    assert_eq!(active.name, "Stick only");
}

#[test]
fn saving_the_text_of_the_active_preset_says_what_it_means_for_the_rules_in_use() {
    let bus = bus_with_keyboard(true);
    let text = "allow id 046d:c31c\n";
    let store = Arc::new(FakeStore::with(&[("saved-desk", "Desk", text)]));
    let mut ui = Frontend::start(&bus, store, TempDir::new());
    ui.library("the saved preset, with Apply", |view| {
        view.can_apply && view.presets.is_saved("saved-desk")
    });
    ui.helper_known();
    ui.mark();
    ui.session.apply_preset("saved-desk".to_owned());
    let answer = ui.applied();
    assert!(answer.is_done(), "{answer:?}");
    ui.active("the preset active", |view| {
        view.id.as_deref() == Some("saved-desk") && view.status == Status::Active
    });

    ui.mark();
    ui.session.edit_preset(EditRequest {
        tag: 1,
        preset: "saved-desk".to_owned(),
        change: EditChange::Text(format!("{text}block id 1234:5678\n")),
        expected: text.to_owned(),
        label: String::new(),
    });
    let answer = ui.edited(1);
    assert_eq!(
        (answer.message, answer.tone),
        (Some(Message::text_saved(true)), Tone::Positive)
    );
}

#[test]
fn applying_a_preset_equal_to_the_live_rules_makes_it_active() {
    let bus = bus_with_keyboard(true);
    let store = Arc::new(FakeStore::with(&[(
        "saved-desk",
        "Desk",
        "allow id 046d:c31c\n",
    )]));
    let mut ui = Frontend::start(&bus, store, TempDir::new());
    ui.library("the saved preset, with Apply", |view| {
        view.can_apply && view.presets.is_saved("saved-desk")
    });
    ui.helper_known();

    ui.mark();
    ui.session.apply_preset("saved-desk".to_owned());
    let answer = ui.applied();
    assert!(answer.is_done(), "{answer:?}");
    assert_eq!(ui.live_rules(), ["allow id 046d:c31c"]);
    // nothing was written, so the Helper was not asked to apply: the session names the preset
    let active = ui.active("the preset active", |view| {
        view.id.as_deref() == Some("saved-desk") && view.status == Status::Active
    });
    assert_eq!(active.name, "Desk");
    ui.run_for(Duration::from_millis(200));
    assert_eq!(*ui.named.lock().unwrap(), ["saved-desk"]);
    assert_eq!(
        bus.held.lock().unwrap().state.active_preset.as_deref(),
        Some("saved-desk")
    );
}

#[test]
fn without_the_helper_applying_a_preset_equal_to_the_live_rules_names_nothing() {
    let bus = bus_with_keyboard(false);
    let store = Arc::new(FakeStore::with(&[(
        "saved-desk",
        "Desk",
        "allow id 046d:c31c\n",
    )]));
    let mut ui = Frontend::start(&bus, store, TempDir::new());
    ui.library("the saved preset, with Apply", |view| {
        view.can_apply && view.presets.is_saved("saved-desk")
    });
    ui.until("no Helper", |event| {
        (*event == Event::Helper(None)).then_some(())
    });

    ui.mark();
    ui.session.apply_preset("saved-desk".to_owned());
    let answer = ui.applied();
    assert!(answer.is_done(), "{answer:?}");
    ui.run_for(Duration::from_millis(200));
    assert!(
        ui.named.lock().unwrap().is_empty(),
        "no Helper to name it to"
    );
}

#[test]
fn the_presets_are_shown_against_the_connection_the_protection_and_the_active_preset() {
    let bus = bus_with_keyboard(true);
    let store = Arc::new(FakeStore::with(&[
        ("saved-desk", "Desk", "allow id 046d:c31c\n"),
        ("saved-stick", "Stick only", "allow id 0781:5567\n"),
    ]));
    let mut ui = Frontend::start(&bus, store, TempDir::new());
    // connected, the protection and the saved presets known: the session says what Apply of each does
    let view = ui.library("Apply offered", |view| {
        view.can_apply && view.row("saved-stick").is_some_and(|row| row.apply.enabled)
    });
    assert!(view.connected && view.can_generate && view.can_save);
    assert!(!view.unprotected, "the Helper keeps them");
    assert_eq!(view.modified, None);
    ui.helper_known();

    // the preset that equals the live rules becomes the active one, in effect: its row says so
    ui.mark();
    ui.session.apply_preset("saved-desk".to_owned());
    let answer = ui.applied();
    assert!(answer.is_done(), "{answer:?}");
    // in effect once the live rules are listed: until then it is not known whether they still equal it
    let view = ui.library("the active preset in effect in its row", |view| {
        view.row("saved-desk")
            .is_some_and(|row| row.active && !row.apply.enabled)
            && view.busy != Some(Busy::Working)
    });
    let desk = view.row("saved-desk").expect("Desk");
    assert!(!desk.modified, "in effect: {desk:?}");
    assert!(
        view.row("saved-stick")
            .is_some_and(|row| !row.active && row.apply.enabled)
    );

    // the live policy moves away from it: the row and the notice say Modified
    a_rule_appears(&bus);
    ui.session.window_active(true);
    let view = ui.library("Modified", |view| view.modified.is_some());
    assert_eq!(
        view.modified,
        Some(super::ModifiedNotice {
            id: "saved-desk".into(),
            name: "Desk".into(),
            can_save_into: true,
        })
    );
    let desk = view.row("saved-desk").expect("Desk");
    assert!(desk.active && desk.modified && desk.apply.enabled);
    assert!(
        view.rules("saved-desk")
            .is_some_and(|rules| rules.modified && rules.can_apply)
    );

    // while Paused nothing is applied, and each row says to end it first
    ui.mark();
    ui.session.pause(15);
    let view = ui.library("Apply shut while Paused", |view| !view.can_apply);
    assert!(view.connected);
    assert_eq!(
        view.row("saved-stick").map(|row| row.apply.hint),
        Some(Some(usbguard_gui_core::presets::ApplyHint::EndPausedFirst))
    );
    assert!(
        view.rules("saved-desk")
            .is_some_and(|rules| !rules.can_apply)
    );

    // a frontend hears of Paused a moment after the session, so it may still ask: the session refuses
    ui.mark();
    ui.session.review_preset("saved-stick".to_owned());
    let answer = ui.until("the review refused", |event| match event {
        Event::Presets(PresetsEvent::Reviewed { answer, review, .. }) => {
            assert_eq!(*review, None);
            Some(answer.clone())
        }
        _ => None,
    });
    assert_eq!(answer.problem, Some(Problem::Paused));
    assert_eq!(answer.message, Some(Message::ApplyPaused));
    ui.mark();
    ui.session.apply_preset("saved-stick".to_owned());
    let answer = ui.applied();
    assert_eq!(answer.problem, Some(Problem::Paused));
    assert_eq!(ui.live_rules().len(), 2, "nothing was written");
}

#[test]
fn nothing_is_reviewed_or_applied_while_the_daemon_is_not_reached() {
    let bus = FakeBus::new(false, false);
    bus.bus().helper = Some(true);
    let store = Arc::new(FakeStore::with(&[(
        "saved-desk",
        "Desk",
        "allow id 046d:c31c\n",
    )]));
    let mut ui = Frontend::start(&bus, store, TempDir::new());
    let view = ui.library("the saved preset", |view| {
        view.store == StoreState::Known && view.presets.is_saved("saved-desk")
    });
    assert!(!view.connected && !view.can_apply);
    ui.mark();
    ui.session.apply_preset("saved-desk".to_owned());
    let answer = ui.applied();
    assert_eq!(answer.problem, Some(Problem::NotRunning));
    assert_eq!(answer.message, Some(Message::ApplyNotRunning));
}

#[test]
fn the_broad_rules_of_an_imported_preset_are_shown_until_the_next_action() {
    let bus = bus_with_keyboard(true);
    let store = Arc::new(FakeStore::with(&[]));
    let dir = TempDir::new();
    let file = dir.0.join("open.conf");
    std::fs::write(&file, "allow id 046d:c31c\nallow\n").unwrap();
    let mut ui = Frontend::start(&bus, store, dir);
    ui.library("the store read", |view| view.store == StoreState::Known);

    ui.mark();
    ui.session.import_preset(file);
    let (id, answer) = ui.done(PresetAction::Import);
    assert!(answer.is_done(), "{answer:?}");
    // the view that came before the answer has the row, not reviewed, and the broad rule
    let view = ui.library("the imported preset", |view| view.row(&id).is_some());
    let rules: Vec<&str> = view
        .imported_broad
        .iter()
        .map(|broad| broad.rule.as_str())
        .collect();
    assert_eq!(rules, ["allow"]);
    let row = view.row(&id).expect("the imported preset");
    assert!(row.not_reviewed && row.warns(), "{row:?}");
    assert!(!row.apply.enabled, "with the store a draft is saved first");

    // an editor that opens has the files read again, which is no action of the user's on a preset: the
    // rules stay
    ui.mark();
    ui.session.preset_editor_opened();
    let view = ui.library("the presets read again", |_| true);
    assert_eq!(view.imported_broad.len(), 1);

    // the next action clears them, whatever it is
    ui.mark();
    ui.session.review_preset(id.clone());
    let view = ui.library("the broad rules gone", |view| {
        view.imported_broad.is_empty()
    });
    assert!(
        view.row(&id).is_some_and(|row| row.not_reviewed),
        "still not applied"
    );
}

#[test]
fn a_draft_is_saved_through_the_helper() {
    let bus = bus_with_keyboard(true);
    let store = Arc::new(FakeStore::with(&[]));
    let mut ui = Frontend::start(&bus, Arc::clone(&store), TempDir::new());
    ui.library("the store read", |view| view.store == StoreState::Known);

    ui.mark();
    ui.session
        .create_preset("Office".to_owned(), "allow id 1234:5678\n".to_owned());
    let (draft, answer) = ui.done(PresetAction::Create);
    assert!(answer.is_done(), "{answer:?}");
    let view = ui.library("the draft", |view| view.presets.get(&draft).is_some());
    assert!(view.presets.unsaved(&draft) && !view.presets.is_saved(&draft));

    ui.mark();
    ui.session.save_preset(draft);
    let (saved, answer) = ui.done(PresetAction::Save);
    assert!(answer.is_done(), "{answer:?}");
    assert_eq!(
        answer.message,
        Some(Message::PresetSaved {
            preset: "Office".to_owned()
        })
    );
    assert_eq!(store.names(), ["Office"]);
    let view = ui.library("the saved preset", |view| view.presets.is_saved(&saved));
    assert!(
        !view.presets.unsaved(&saved),
        "the draft went into the store"
    );
}

#[test]
fn an_edit_the_guard_refuses_is_not_saved_until_confirmed() {
    let bus = bus_with_keyboard(false);
    let mut ui = Frontend::start(&bus, Arc::new(FakeStore::default()), TempDir::new());
    ui.library("the presets", |view| view.store == StoreState::Known);
    ui.mark();
    ui.session
        .create_preset("Desk".to_owned(), "allow id 046d:c31c\n".to_owned());
    let (id, _) = ui.done(PresetAction::Create);
    let view = ui.library("the preset", |view| view.presets.get(&id).is_some());
    let rules = view.rules(&id).expect("the preset is listed");
    let expected = rules.rows[0].0.raw.clone();

    let block = |tag| EditRequest {
        tag,
        preset: id.clone(),
        change: EditChange::Rule(Edit::SetTarget {
            at: 0,
            target: Target::Block,
        }),
        expected: expected.clone(),
        label: "Keyboard".to_owned(),
    };
    ui.mark();
    ui.session.edit_preset(block(1));
    // the edit waits for the answer to its question, which names the rule by its label
    let (serial, question) = ui.asked(Asking::Edit);
    let Message::LockoutChange { names, .. } = &question.text else {
        panic!("{question:?}");
    };
    assert_eq!(names.len(), 1, "the keyboard would stop working: {names:?}");
    assert_eq!(
        question,
        Message::edit_lockout(
            Action::Target,
            false,
            RowText::Own("Keyboard".to_owned()),
            names
        )
    );
    let view = ui.library("the preset again", |_| true);
    assert_eq!(
        view.rules(&id).unwrap().rows[0].0.raw,
        expected,
        "the rule was not changed"
    );
    // cancelled, the edit ends with nothing to tell
    ui.session.answer(Asking::Edit, serial, false);
    let answer = ui.edited(1);
    assert_eq!(
        (answer.problem, answer.message),
        (Some(Problem::Lockout), None)
    );
    // an answer to a question no longer open does nothing
    ui.session.answer(Asking::Edit, serial, true);

    ui.mark();
    ui.session.edit_preset(block(2));
    let (serial, _) = ui.asked(Asking::Edit);
    ui.session.answer(Asking::Edit, serial, true);
    let answer = ui.edited(2);
    assert!(answer.is_done(), "{answer:?}");
    // why: the view is sent again when what the presets are shown against changes, so the edit is waited for
    ui.library("the edited preset", |view| {
        view.rules(&id)
            .is_some_and(|rules| rules.rows[0].0.target == Some(Target::Block))
    });
}

#[test]
fn an_edit_knows_what_it_is() {
    let handle = usbguard_gui_core::daemon::DeviceHandle(7);
    for (change, action) in [
        (EditChange::Rule(Edit::Delete { at: 0 }), Action::Delete),
        (EditChange::Rule(Edit::moved(1, true)), Action::MoveUp),
        (EditChange::Text("allow\n".to_owned()), Action::Text),
        (EditChange::Add("allow".to_owned()), Action::Add),
        (
            EditChange::Device {
                handle,
                only_port: false,
            },
            Action::Add,
        ),
    ] {
        assert_eq!(change.action(), action, "{change:?}");
    }
}

#[test]
fn an_interrupted_change_is_found_on_connecting_and_settled() {
    let bus = FakeBus::new(true, true);
    bus.bus().helper = Some(true);
    let dir = TempDir::new();
    // a change from no rules to one was cut off before it wrote anything
    dir.journal()
        .write(&Journal {
            old: Vec::new(),
            target: vec![rule("allow id 1234:5678")],
        })
        .unwrap();
    let mut ui = Frontend::start(&bus, Arc::new(FakeStore::default()), dir);
    ui.guide(Guide::Checking);
    ui.guide(Guide::Interrupted);
    let found = ui.until("the interrupted change", |event| match event {
        Event::FirstRun(FirstRunEvent::Checked { interrupted, .. }) => Some(interrupted.clone()),
        _ => None,
    });
    let found = found.expect("an interrupted change");
    assert_eq!((found.old, found.target), (0, 1));

    ui.mark();
    ui.session.settle_interrupted(true);
    let answer = ui.until("the change settled", |event| match event {
        Event::FirstRun(FirstRunEvent::Settled { answer, .. }) => Some(answer.clone()),
        _ => None,
    });
    assert!(answer.is_done(), "{answer:?}");
    // the session looks again by itself: nothing is left to settle, and the policy is still empty
    ui.guide(Guide::Generate);
}

#[test]
fn a_settle_asked_while_a_first_run_job_runs_is_kept_and_made_once_it_ends() {
    let bus = FakeBus::new(true, true);
    bus.bus().helper = Some(true);
    let dir = TempDir::new();
    dir.journal()
        .write(&Journal {
            old: Vec::new(),
            target: vec![rule("allow id 1234:5678")],
        })
        .unwrap();
    let gate = Arc::new(JobGate::closed());
    let mut ui =
        Frontend::start_gated(&bus, Arc::new(FakeStore::default()), dir, Arc::clone(&gate));
    // the look for the record runs, waiting at the gate
    ui.until("the look under way", |event| {
        (*event == Event::FirstRun(FirstRunEvent::Busy(Work::Busy))).then_some(())
    });
    ui.mark();
    ui.session.settle_interrupted(true);
    ui.run_for(Duration::from_millis(100));
    gate.open();
    let answer = ui.until("the change settled", |event| match event {
        Event::FirstRun(FirstRunEvent::Settled { answer, .. }) => Some(answer.clone()),
        _ => None,
    });
    assert!(answer.is_done(), "{answer:?}");
}

#[test]
fn a_first_policy_stopped_by_an_interrupted_change_leads_to_its_page() {
    let bus = FakeBus::new(true, true);
    bus.bus().helper = Some(true);
    let keyboard = bus
        .fake
        .plug(PluggedDevice::new(0x046d, 0xc31c, "Keyboard"));
    let dir = TempDir::new();
    let journal = dir.journal();
    let mut ui = Frontend::start(&bus, Arc::new(FakeStore::default()), dir);
    ui.guide(Guide::Generate);
    // the page's devices are listed, as they are before the user can choose
    ui.until("the devices listed", |event| {
        matches!(event, Event::FirstRun(FirstRunEvent::Loaded { .. })).then_some(())
    });
    // another copy of the app was cut off in a change meanwhile
    journal
        .write(&Journal {
            old: Vec::new(),
            target: vec![rule("allow id 1234:5678")],
        })
        .unwrap();

    ui.mark();
    ui.session.generate_policy(vec![keyboard]);
    let answer = ui.until("the answer", |event| match event {
        Event::FirstRun(FirstRunEvent::Generated { answer, .. }) => Some(answer.clone()),
        _ => None,
    });
    assert_eq!(answer.problem, Some(Problem::Pending));
    assert_eq!(answer.message, None, "nothing to tell");
    // the page heard that the rules were being written, and that it ended, before the answer
    let work: Vec<Work> = ui.seen[ui.since..]
        .iter()
        .filter_map(|event| match event {
            Event::FirstRun(FirstRunEvent::Busy(work)) => Some(*work),
            _ => None,
        })
        .collect();
    assert_eq!(work[..2], [Work::Writing, Work::Idle], "{work:?}");
    // the session looks for the record by itself, and the guide moves to its page
    ui.guide(Guide::Interrupted);
    assert_eq!(ui.live_rules().len(), 0, "nothing was written");
}

/// A daemon with no rules, the Helper and a keyboard connected: the first run.
fn bus_for_the_first_run() -> FakeBus {
    let bus = FakeBus::new(true, true);
    bus.bus().helper = Some(true);
    let _keyboard = bus
        .fake
        .plug(PluggedDevice::new(0x046d, 0xc31c, "Keyboard"));
    bus
}

/// Someone else writes a rule while the first-run page is open.
fn a_rule_appears(bus: &FakeBus) {
    futures_executor::block_on(bus.fake.append_rule(
        &rule("allow id 1234:5678"),
        Position::Last,
        false,
    ))
    .unwrap();
}

#[test]
fn rules_that_appear_before_the_devices_are_listed_are_read_by_the_session_itself() {
    let bus = bus_for_the_first_run();
    let mut ui = Frontend::start(&bus, Arc::new(FakeStore::default()), TempDir::new());
    ui.guide(Guide::Generate);
    // the session lists the devices by itself as the page comes up, and reviews what is ticked
    ui.until("the devices listed", |event| match event {
        Event::FirstRun(FirstRunEvent::Loaded { answer, .. }) => answer.is_done().then_some(()),
        _ => None,
    });
    ui.until("the first review", |event| {
        matches!(event, Event::FirstRun(FirstRunEvent::Reviewed { .. })).then_some(())
    });
    a_rule_appears(&bus);

    // the user comes back to a section the page covers: they are listed again
    ui.mark();
    ui.session.section_shown(Section::Devices);
    let answer = ui.until("the devices listed again", |event| match event {
        Event::FirstRun(FirstRunEvent::Loaded { answer, .. }) => Some(answer.clone()),
        _ => None,
    });
    assert_eq!(answer.problem, Some(Problem::NotEmpty));
    assert_eq!(answer.message, None, "nothing to tell");
    // the session connects again by itself and finds the policy
    ui.until("the policy read again", |event| {
        (*event == Event::PolicyEmpty(false)).then_some(())
    });
}

#[test]
fn rules_that_appear_before_a_choice_is_reviewed_are_read_by_the_session_itself() {
    let bus = bus_for_the_first_run();
    let mut ui = Frontend::start(&bus, Arc::new(FakeStore::default()), TempDir::new());
    ui.guide(Guide::Generate);
    let keyboard = ui.until("the devices listed", |event| match event {
        Event::FirstRun(FirstRunEvent::Loaded { candidates, .. }) => candidates
            .first()
            .map(|(candidate, _)| candidate.row.handle),
        _ => None,
    });
    ui.until("the first review", |event| {
        matches!(event, Event::FirstRun(FirstRunEvent::Reviewed { .. })).then_some(())
    });
    a_rule_appears(&bus);

    ui.mark();
    ui.session.review_choice(vec![keyboard]);
    let answer = ui.until("the choice reviewed", |event| match event {
        Event::FirstRun(FirstRunEvent::Reviewed { answer, .. }) => Some(answer.clone()),
        _ => None,
    });
    assert_eq!(answer.problem, Some(Problem::NotEmpty));
    ui.until("the policy read again", |event| {
        (*event == Event::PolicyEmpty(false)).then_some(())
    });
}

#[test]
fn after_a_refused_password_prompt_the_session_looks_again_at_what_is_left() {
    let bus = FakeBus::new(true, true);
    bus.bus().helper = Some(true);
    let dir = TempDir::new();
    dir.journal()
        .write(&Journal {
            old: Vec::new(),
            target: vec![rule("allow id 1234:5678")],
        })
        .unwrap();
    let mut ui = Frontend::start(&bus, Arc::new(FakeStore::default()), dir);
    ui.guide(Guide::Interrupted);

    // finishing the change writes its rule, and the password prompt for that is refused
    bus.fake
        .fail_next(Call::AppendRule, CallFailure::PolkitDenied);
    ui.mark();
    ui.session.settle_interrupted(false);
    let answer = ui.until("the change not settled", |event| match event {
        Event::FirstRun(FirstRunEvent::Settled { answer, .. }) => Some(answer.clone()),
        _ => None,
    });
    assert_eq!(answer.problem, Some(Problem::Denied));
    // the session looks again by itself: the change is still there to settle
    let events = ui.seen[ui.since..].len();
    let found = ui.until("a second look", |event| match event {
        Event::FirstRun(FirstRunEvent::Checked { interrupted, .. }) => Some(interrupted.clone()),
        _ => None,
    });
    assert!(events > 0 && found.is_some(), "{found:?}");
    assert_eq!(ui.live_rules().len(), 0, "nothing was written");
}

#[test]
fn the_rules_are_listed_again_when_their_section_is_shown() {
    let bus = bus_with_keyboard(true);
    let mut ui = Frontend::start(&bus, Arc::new(FakeStore::default()), TempDir::new());
    // connected and nothing left unfinished: the Rules page itself shows
    ui.guide(Guide::Checking);
    ui.mark();
    ui.guide(Guide::None);
    // the daemon says nothing when its rules change
    a_rule_appears(&bus);
    ui.mark();
    ui.session.section_shown(Section::Rules);
    // a listing asked for before the rule appeared may still arrive: the one that follows has it
    ui.until("the rules listed again", |event| match event {
        Event::Rules(Rules::Listed { lines, .. }) => (lines.len() == 2).then_some(()),
        _ => None,
    });
}

/// How many times the devices to choose from were listed since the last mark.
fn listings(ui: &Frontend) -> usize {
    ui.seen[ui.since..]
        .iter()
        .filter(|event| matches!(event, Event::FirstRun(FirstRunEvent::Loaded { .. })))
        .count()
}

/// The first run starts while every job waits on `gate`, and a second look for an interrupted change is
/// asked for behind the first: let through, the first look ends, the second runs and waits, and the page to
/// write a first policy comes up with its listing waiting behind that look.
fn the_page_comes_up_while_a_look_runs(bus: &FakeBus, gate: &Arc<JobGate>) -> Frontend {
    let mut ui = Frontend::start_gated(
        bus,
        Arc::new(FakeStore::default()),
        TempDir::new(),
        Arc::clone(gate),
    );
    let busy = |ui: &mut Frontend| {
        ui.until("a look under way", |event| {
            (*event == Event::FirstRun(FirstRunEvent::Busy(Work::Busy))).then_some(())
        });
    };
    busy(&mut ui);
    ui.mark();
    ui.session.retry_interrupted();
    ui.until("connected again", |event| {
        matches!(event, Event::Connection(state) if state.is_connected()).then_some(())
    });
    ui.run_for(Duration::from_millis(100));
    ui.mark();
    gate.permit();
    busy(&mut ui);
    ui.guide(Guide::Generate);
    ui
}

#[test]
fn a_listing_asked_for_while_a_look_runs_is_made_once_it_ends() {
    let bus = bus_for_the_first_run();
    let gate = Arc::new(JobGate::closed());
    let mut ui = the_page_comes_up_while_a_look_runs(&bus, &gate);
    ui.run_for(Duration::from_millis(100));
    assert_eq!(listings(&ui), 0, "the look runs still");
    gate.open();
    ui.until("the devices listed after the look", |event| {
        matches!(event, Event::FirstRun(FirstRunEvent::Loaded { .. })).then_some(())
    });
}

#[test]
fn rules_asked_for_while_a_first_run_job_runs_are_written_once_it_ends() {
    let bus = bus_for_the_first_run();
    let gate = Arc::new(JobGate::closed());
    let mut ui = the_page_comes_up_while_a_look_runs(&bus, &gate);
    ui.mark();
    // nothing chosen: the answer is the proof that the request was not dropped
    ui.session.generate_policy(Vec::new());
    ui.run_for(Duration::from_millis(100));
    gate.open();
    let answer = ui.until("the answer", |event| match event {
        Event::FirstRun(FirstRunEvent::Generated { answer, .. }) => Some(answer.clone()),
        _ => None,
    });
    assert_eq!(answer.problem, Some(Problem::NothingChosen));
}

#[test]
fn rules_asked_for_while_a_job_runs_are_not_written_when_the_page_left_meanwhile() {
    let bus = bus_for_the_first_run();
    let gate = Arc::new(JobGate::closed());
    let mut ui = the_page_comes_up_while_a_look_runs(&bus, &gate);
    ui.mark();
    ui.session.generate_policy(Vec::new());
    ui.session.skip_first_run();
    ui.guide(Guide::None);
    gate.open();
    ui.run_for(Duration::from_millis(300));
    let written = ui.seen[ui.since..]
        .iter()
        .any(|event| matches!(event, Event::FirstRun(FirstRunEvent::Generated { .. })));
    assert!(!written, "{:#?}", &ui.seen[ui.since..]);
}

#[test]
fn a_settle_asked_while_a_job_runs_is_dropped_when_there_is_no_change_to_settle() {
    let bus = FakeBus::new(true, true);
    bus.bus().helper = Some(true);
    let gate = Arc::new(JobGate::closed());
    let mut ui = Frontend::start_gated(
        &bus,
        Arc::new(FakeStore::default()),
        TempDir::new(),
        Arc::clone(&gate),
    );
    ui.until("the look under way", |event| {
        (*event == Event::FirstRun(FirstRunEvent::Busy(Work::Busy))).then_some(())
    });
    ui.mark();
    ui.session.settle_interrupted(true);
    gate.open();
    // the look finds no record: the page is not the interrupted change's
    ui.guide(Guide::Generate);
    ui.run_for(Duration::from_millis(300));
    let settled = ui.seen[ui.since..]
        .iter()
        .any(|event| matches!(event, Event::FirstRun(FirstRunEvent::Settled { .. })));
    assert!(!settled, "{:#?}", &ui.seen[ui.since..]);
}

#[test]
fn a_listing_asked_for_is_not_made_when_the_page_left_meanwhile() {
    let bus = bus_for_the_first_run();
    let gate = Arc::new(JobGate::closed());
    let mut ui = the_page_comes_up_while_a_look_runs(&bus, &gate);
    // the user skips the first policy while the look runs
    ui.mark();
    ui.session.skip_first_run();
    ui.guide(Guide::None);
    gate.open();
    ui.until("the look over", |event| {
        (*event == Event::FirstRun(FirstRunEvent::Busy(Work::Idle))).then_some(())
    });
    ui.run_for(Duration::from_millis(200));
    assert_eq!(listings(&ui), 0, "{:#?}", &ui.seen[ui.since..]);
}

#[test]
fn a_section_shown_while_the_first_listing_runs_lists_nothing_more() {
    let bus = bus_for_the_first_run();
    let gate = Arc::new(JobGate::closed());
    let mut ui = Frontend::start_gated(
        &bus,
        Arc::new(FakeStore::default()),
        TempDir::new(),
        Arc::clone(&gate),
    );
    ui.until("the look under way", |event| {
        (*event == Event::FirstRun(FirstRunEvent::Busy(Work::Busy))).then_some(())
    });
    // the look ends, the page comes up, and its listing waits
    ui.mark();
    gate.permit();
    ui.guide(Guide::Generate);
    ui.until("the listing under way", |event| {
        (*event == Event::FirstRun(FirstRunEvent::Busy(Work::Busy))).then_some(())
    });
    // the frontend says its section as the page comes up: the listing that runs is the one the page shows
    ui.session.section_shown(Section::Devices);
    gate.open();
    ui.until("the first review", |event| {
        matches!(event, Event::FirstRun(FirstRunEvent::Reviewed { .. })).then_some(())
    });
    ui.run_for(Duration::from_millis(200));
    assert_eq!(listings(&ui), 1);
}

#[test]
fn the_session_decides_what_follows_a_section_shown() {
    use super::first_run::{Running, Shown, after_showing, listed_after};

    // the first run's page comes up over a section that reads the daemon: its devices are listed again,
    // whether no section was said before or one the page does not cover
    for section in [Section::Devices, Section::Rules, Section::Ports] {
        for last in [None, Some(Section::Presets), Some(Section::Settings)] {
            assert_eq!(
                after_showing(Guide::Generate, last, section),
                Shown::ListCandidates,
                "{last:?} then {section:?}"
            );
        }
        // the page was up already, over the same section or another it covers: the ticks stay
        for last in [Section::Devices, Section::Rules, Section::Ports] {
            assert_eq!(
                after_showing(Guide::Generate, Some(last), section),
                Shown::Nothing,
                "{last:?} then {section:?}"
            );
        }
    }
    assert_eq!(
        after_showing(Guide::Generate, Some(Section::Devices), Section::Presets),
        Shown::Nothing
    );
    // the Rules page itself: its rules are listed again each time, and under any other guide page nothing is
    for last in [None, Some(Section::Rules), Some(Section::Devices)] {
        assert_eq!(
            after_showing(Guide::None, last, Section::Rules),
            Shown::ListRules
        );
    }
    for guide in [Guide::NotRunning, Guide::Checking, Guide::Interrupted] {
        assert_eq!(after_showing(guide, None, Section::Rules), Shown::Nothing);
    }
    for section in [Section::Devices, Section::Presets, Section::Settings] {
        assert_eq!(after_showing(Guide::None, None, section), Shown::Nothing);
    }

    // a listing asked for while a job runs waits for a look or a settling, and is dropped behind a listing
    // or the writing of the policy
    assert!(listed_after(Running::Other));
    assert!(!listed_after(Running::Listing));
    assert!(!listed_after(Running::Generating));
}

#[test]
fn the_session_decides_what_follows_a_first_run_answer() {
    use super::first_run::{Next, after_generating, after_listing, after_settling};
    use usbguard_gui_core::first_run::Failure;

    assert_eq!(after_listing(&Failure::NotEmpty), Next::Reconnect);
    assert_eq!(after_listing(&Failure::Pending), Next::Nothing);

    // written, or someone else wrote a policy: the rules are read again
    assert_eq!(after_generating(None, false), (Next::Reconnect, false));
    assert_eq!(
        after_generating(Some(Problem::NotEmpty), false),
        (Next::Reconnect, false)
    );
    assert_eq!(
        after_generating(Some(Problem::Pending), false),
        (Next::Check, false)
    );
    // the user can put these right
    for problem in [Problem::Lockout, Problem::NothingChosen] {
        assert_eq!(
            after_generating(Some(problem), false),
            (Next::Nothing, true)
        );
    }
    // a change cut off half way goes on on the page of the interrupted change
    for problem in [Problem::Denied, Problem::NotRunning, Problem::Error] {
        assert_eq!(after_generating(Some(problem), true), (Next::Check, true));
        assert_eq!(
            after_generating(Some(problem), false),
            (Next::Nothing, false)
        );
    }

    assert_eq!(after_settling(None), Next::CheckAndReconnect);
    assert_eq!(after_settling(Some(Problem::Denied)), Next::Check);
    assert_eq!(after_settling(Some(Problem::Lockout)), Next::Nothing);
    assert_eq!(after_settling(Some(Problem::NotRunning)), Next::Nothing);
}

#[test]
fn finishing_an_interrupted_apply_of_a_saved_preset_applies_that_preset() {
    let bus = FakeBus::new(true, true);
    bus.bus().helper = Some(true);
    let dir = TempDir::new();
    // an apply of the saved preset "office" was cut off before it wrote anything
    dir.journal()
        .write(&Journal {
            old: Vec::new(),
            target: vec![rule("allow id 1234:5678")],
        })
        .unwrap();
    File::<State>::open(Some(dir.0.join("state.toml")))
        .update(|state| state.applying_preset = Some("office".to_owned()))
        .unwrap();
    let store = Arc::new(FakeStore::with(&[(
        "office",
        "Office",
        "allow id 1234:5678\n",
    )]));
    let mut ui = Frontend::start(&bus, store, dir);
    ui.library("the saved preset", |view| view.presets.is_saved("office"));
    ui.guide(Guide::Interrupted);

    ui.mark();
    ui.session.settle_interrupted(false);
    let answer = ui.until("the change settled", |event| match event {
        Event::FirstRun(FirstRunEvent::Settled { answer, .. }) => Some(answer.clone()),
        _ => None,
    });
    assert!(answer.is_done(), "{answer:?}");
    assert_eq!(ui.live_rules(), ["allow id 1234:5678"]);
    // the Helper made it active as the preset's apply: nothing was named to it afterwards
    assert_eq!(
        bus.held.lock().unwrap().state.active_preset.as_deref(),
        Some("office")
    );
    ui.run_for(Duration::from_millis(200));
    assert!(
        ui.named.lock().unwrap().is_empty(),
        "SetActivePreset was not called"
    );
}

#[test]
fn without_the_helper_there_is_no_active_preset() {
    let bus = bus_with_keyboard(false);
    // what a Helper would say if one answered
    bus.held.lock().unwrap().state.active_preset = Some("desk".to_owned());
    let mut ui = Frontend::start(&bus, Arc::new(FakeStore::default()), TempDir::new());
    ui.until("no Helper", |event| {
        (*event == Event::Helper(None)).then_some(())
    });
    ui.until("the rules", |event| {
        matches!(event, Event::Rules(crate::Rules::Listed { .. })).then_some(())
    });

    // the live rules saved as a preset: made, and still not active
    ui.mark();
    ui.session.save_live_as("Live".to_owned());
    let answer = ui.until("the save", |event| match event {
        Event::Presets(PresetsEvent::ActiveSaved { answer, .. }) => Some(answer.clone()),
        _ => None,
    });
    assert_eq!(
        answer,
        Answer::done(Some(Message::PresetSavedInto {
            preset: "Live".to_owned()
        })),
        "it is not said to be the active preset"
    );
    ui.run_for(Duration::from_millis(200));
    let views: Vec<&ActiveView> = ui
        .seen
        .iter()
        .filter_map(|event| match event {
            Event::Presets(PresetsEvent::Active(view)) => Some(view),
            _ => None,
        })
        .collect();
    assert_ne!(views.len(), 0, "the active preset was shown");
    for view in views {
        assert_eq!((view.id.as_deref(), view.status), (None, Status::None));
    }
    assert_eq!(
        bus.held.lock().unwrap().state.active_preset.as_deref(),
        Some("desk"),
        "nothing was named to a Helper"
    );
}

#[test]
fn the_live_rules_saved_before_the_helper_answered_become_the_active_preset() {
    let bus = bus_with_keyboard(true);
    let gate = Arc::new(Gate::default());
    *gate.shut.lock().unwrap() = true;
    let store = Arc::new(FakeStore::with(&[]));
    let mut ui = Frontend::start_behind(&bus, store, TempDir::new(), &gate);
    ui.until("the rules", |event| {
        matches!(event, Event::Rules(crate::Rules::Listed { .. })).then_some(())
    });

    // the Helper has not answered yet: whether the preset becomes the active one is not known, so the save waits
    ui.session.save_live_as("Live".to_owned());
    assert!(
        !ui.seen
            .iter()
            .any(|event| matches!(event, Event::Helper(_))),
        "the Helper's answer is held back"
    );
    gate.open();
    let answer = ui.until("the save", |event| match event {
        Event::Presets(PresetsEvent::ActiveSaved {
            into: false,
            answer,
        }) => Some(answer.clone()),
        _ => None,
    });
    assert_eq!(
        answer,
        Answer::done(Some(Message::PresetSavedAsActive {
            preset: "Live".to_owned()
        }))
    );
    assert!(
        ui.seen
            .iter()
            .any(|event| matches!(event, Event::Helper(Some(_)))),
        "the save followed the Helper's answer"
    );

    // saved, the draft is named to the Helper and is the active preset; Save is offered once the saved
    // presets have been read, and one asked for before that is not taken
    let view = ui.library("the draft, with Save offered", |view| {
        view.can_save && view.rows.iter().any(|row| row.name == "Live")
    });
    let draft = view.rows[0].id.clone();
    ui.mark();
    ui.session.save_preset(draft);
    let (saved, answer) = ui.done(PresetAction::Save);
    assert!(answer.is_done(), "{answer:?}");
    ui.active("the preset active", |view| {
        view.id.as_deref() == Some(saved.as_str()) && view.status == Status::Active
    });
}

#[test]
fn a_save_asked_for_while_the_saved_presets_are_not_known_is_answered() {
    let bus = bus_with_keyboard(true);
    let store = Arc::new(FakeStore::with(&[]));
    store.set_readable(false);
    let mut ui = Frontend::start(&bus, store, TempDir::new());
    ui.library("the store unreadable", |view| {
        matches!(view.store, StoreState::Unreadable(_))
    });
    ui.session
        .create_preset("Desk".to_owned(), "allow id 046d:c31c\n".to_owned());
    let (draft, answer) = ui.done(PresetAction::Create);
    assert!(answer.is_done(), "{answer:?}");

    // Save is not offered, but a frontend that asks all the same is told why not
    ui.mark();
    ui.session.save_preset(draft);
    let (_, answer) = ui.done(PresetAction::Save);
    assert_eq!(
        answer,
        Answer::failed(Problem::Error, Some(Message::store_unreadable()))
    );
    ui.mark();
    ui.session.save_all_presets();
    let (_, answer) = ui.done(PresetAction::SaveAll);
    assert_eq!(
        answer,
        Answer::failed(Problem::Error, Some(Message::store_unreadable()))
    );
}

#[test]
fn a_panic_on_the_services_thread_leaves_the_services_running() {
    let bus = bus_with_keyboard(false);
    let mut ui = Frontend::start(&bus, Arc::new(FakeStore::default()), TempDir::new());
    ui.library("the presets", |view| view.store == StoreState::Known);
    ui.session.service(|_| panic!("a bug in a service"));
    ui.mark();
    ui.session
        .create_preset("Desk".to_owned(), "allow id 046d:c31c\n".to_owned());
    let (_, answer) = ui.done(PresetAction::Create);
    assert!(answer.is_done(), "{answer:?}");
}

#[test]
fn a_job_that_stops_unexpectedly_is_a_failure() {
    let failure = super::first_run::stopped(true);
    assert_eq!(failure.key(), "error");
    assert_eq!(failure.detail(), "the operation stopped before it finished");
    assert!(
        failure.unfinished(),
        "a write that stops may leave a journal to look for"
    );
}

#[test]
fn only_a_journal_answer_has_a_journal_problem() {
    let said = Some(usbguard_gui_core::text::Message::DeviceWithoutName);
    assert!(
        Answer::failed(Problem::Journal, said.clone())
            .journal_problem()
            .is_some()
    );
    assert!(
        Answer::failed(Problem::Journal, None)
            .journal_problem()
            .is_none()
    );
    assert!(Answer::done(said).journal_problem().is_none());
}

#[test]
fn an_edit_request_takes_a_tag_of_its_own() {
    let make = || {
        EditRequest::new(
            "p".to_owned(),
            EditChange::Add(String::new()),
            String::new(),
            String::new(),
        )
    };
    assert_ne!(make().tag, make().tag);
}

#[test]
fn a_port_template_goes_into_the_active_preset_which_the_ports_name() {
    let bus = bus_with_keyboard(true);
    let store = Arc::new(FakeStore::with(&[(
        "saved-desk",
        "Desk",
        "allow id 046d:c31c\n",
    )]));
    let mut ui = Frontend::start(&bus, store, TempDir::new());
    ui.library("the saved preset, with Apply", |view| {
        view.can_apply && view.presets.is_saved("saved-desk")
    });
    ui.helper_known();
    let socket = crate::ports_view::tests::entry("a", &["8-1", "9-1"]);

    // no active preset: there is nothing to write a template into
    ui.mark();
    let tag = ui.session.write_port_template(&socket, Choice::Block);
    let answer = ui.edited(tag);
    assert_eq!(answer.problem, Some(Problem::NotFound));
    // the answer is the finished sentence: that it was not written, and why
    assert_eq!(
        (answer.message, answer.tone),
        (
            Message::template_error(&usbguard_gui_core::editor::EditError::NotFound),
            Tone::Warning
        )
    );

    ui.mark();
    ui.session.apply_preset("saved-desk".to_owned());
    let answer = ui.applied();
    assert!(answer.is_done(), "{answer:?}");
    // the ports say which preset a template is written into
    ui.until("the ports with the active preset", |event| match event {
        Event::Ports(view) if view.preset.as_deref() == Some("Desk") => Some(()),
        _ => None,
    });

    // the session names the preset and makes the edit from its rules as they are
    ui.mark();
    let tag = ui.session.write_port_template(&socket, Choice::Block);
    let action = ui.until("the template's end", |event| match event {
        Event::Presets(PresetsEvent::Edited {
            tag: done,
            action,
            answer,
            ..
        }) if *done == tag => {
            assert!(answer.is_done(), "{answer:?}");
            // the answer says which preset it was written into
            assert_eq!(
                (answer.message.clone(), answer.tone),
                (
                    Some(Message::template_written("Desk".to_owned())),
                    Tone::Positive
                )
            );
            Some(*action)
        }
        _ => None,
    });
    assert_eq!(action, Action::PortTemplate);
    let view = ui.library("the preset with the template", |view| {
        view.rules("saved-desk")
            .is_some_and(|rules| rules.rows.len() == 2)
    });
    let rows = view.rules("saved-desk").unwrap().rows;
    assert_eq!(rows[0].0.target, Some(Target::Block), "at the top");
    assert_eq!(rows[0].0.port, "8-1, 9-1");
}

#[test]
fn the_ports_are_not_sent_again_when_a_listing_or_the_presets_change_nothing_of_them() {
    let bus = bus_with_keyboard(true);
    let store = Arc::new(FakeStore::with(&[(
        "saved-desk",
        "Desk",
        "allow id 046d:c31c\n",
    )]));
    let mut ui = Frontend::start(&bus, store, TempDir::new());
    ui.library("the saved preset, with Apply", |view| {
        view.can_apply && view.presets.is_saved("saved-desk")
    });
    ui.helper_known();
    ui.session.apply_preset("saved-desk".to_owned());
    ui.until("the ports with the active preset", |event| match event {
        Event::Ports(view) if view.preset.as_deref() == Some("Desk") => Some(()),
        _ => None,
    });
    // what the start and the apply set going has ended
    ui.run_for(Duration::from_millis(300));

    ui.mark();
    ui.session.refresh_rules();
    ui.until("the same rules listed again", |event| match event {
        Event::Rules(crate::Rules::Listed { changes, .. }) => {
            assert_eq!(changes.as_deref(), Some(&[][..]), "nothing changed");
            Some(())
        }
        _ => None,
    });
    ui.session.reload_presets();
    ui.library("the same presets read again", |_| true);
    ui.run_for(Duration::from_millis(300));
    let again: Vec<&Event> = ui.seen[ui.since..]
        .iter()
        .filter(|event| matches!(event, Event::Ports(_)))
        .collect();
    assert_eq!(again, Vec::<&Event>::new(), "the ports say what they said");
}

#[test]
fn the_presets_carry_the_connected_devices_an_editor_offers() {
    let bus = bus_with_keyboard(false);
    let mut ui = Frontend::start(&bus, Arc::new(FakeStore::default()), TempDir::new());
    let view = ui.library("the presets with the keyboard", |view| {
        view.devices.len() == 1
    });
    assert_eq!(view.devices[0].name, "Keyboard");
    ui.mark();
    let _stick = bus.fake.plug(PluggedDevice::new(0x0781, 0x5567, "Cruzer"));
    ui.library("the presets with the stick too", |view| {
        view.devices.len() == 2
    });
}

#[test]
fn an_answer_says_how_grave_what_it_tells_is() {
    // what the user can put right is a warning, said in passing
    for problem in [
        Problem::NotFound,
        Problem::EmptyName,
        Problem::InvalidName,
        Problem::NameTaken,
    ] {
        assert_eq!(problem.tone(), Tone::Warning, "{problem:?}");
        assert_eq!(
            Answer::failed(problem, None).tone,
            Tone::Warning,
            "{problem:?}"
        );
    }
    // an error of the system stays until it is dismissed
    for problem in [Problem::Unwritable, Problem::Unparsed, Problem::NotRunning] {
        assert_eq!(
            Answer::failed(problem, None).tone,
            Tone::Error,
            "{problem:?}"
        );
        assert!(Answer::failed(problem, None).tone.stays(), "{problem:?}");
    }
    // a rule that cannot move further: nothing failed and nothing is to put right
    assert_eq!(
        Answer::failed(Problem::AtEdge, None).tone,
        Tone::Information
    );
    assert_eq!(Answer::done(None).tone, Tone::Positive, "what went through");
    // a refused password prompt changed nothing and can be tried again
    assert_eq!(Answer::failed(Problem::Denied, None).tone, Tone::Warning);
    // the session can say that a failure is put right on the page that follows
    let settled_later = Answer::failed(Problem::Unwritable, None).warning();
    assert_eq!(
        (settled_later.problem, settled_later.tone),
        (Some(Problem::Unwritable), Tone::Warning)
    );
}

#[test]
fn a_refusal_of_the_store_is_told_by_its_name() {
    use usbguard_gui_core::daemon::Error;
    let refused = |text: &str| Problem::of_helper(&Error::Refused(text.to_owned()));
    assert_eq!(refused(&StoreError::Changed.to_string()), Problem::Changed);
    assert_eq!(refused(&StoreError::Full.to_string()), Problem::Full);
    assert_eq!(refused("something new"), Problem::Error);
    assert_eq!(Problem::of_helper(&Error::NotAuthorized), Problem::Denied);
    assert_eq!(Problem::of_helper(&Error::NotRunning), Problem::NoHelper);
}

impl Frontend {
    fn withdrawn(&mut self, asking: Asking) {
        self.until(&format!("{asking:?} withdrawn"), |event| {
            (*event == Event::Withdrawn(asking)).then_some(())
        });
    }
}

/// A draft preset "Desk" that allows the one keyboard, with the edit that would block it, ready to send.
fn desk_with_keyboard(ui: &mut Frontend) -> (String, impl Fn(u64) -> EditRequest + use<>) {
    ui.library("the presets", |view| view.store == StoreState::Known);
    ui.mark();
    ui.session
        .create_preset("Desk".to_owned(), "allow id 046d:c31c\n".to_owned());
    let (id, _) = ui.done(PresetAction::Create);
    let view = ui.library("the preset", |view| view.presets.get(&id).is_some());
    let expected = view.rules(&id).expect("the preset is listed").rows[0]
        .0
        .raw
        .clone();
    let preset = id.clone();
    let block = move |tag| EditRequest {
        tag,
        preset: preset.clone(),
        change: EditChange::Rule(Edit::SetTarget {
            at: 0,
            target: Target::Block,
        }),
        expected: expected.clone(),
        label: "Keyboard".to_owned(),
    };
    (id, block)
}

#[test]
fn an_edit_cancelled_ends_and_the_presets_can_be_edited_again() {
    let bus = bus_with_keyboard(false);
    let mut ui = Frontend::start(&bus, Arc::new(FakeStore::default()), TempDir::new());
    let (_, block) = desk_with_keyboard(&mut ui);
    ui.mark();
    ui.session.edit_preset(block(1));
    let (serial, _) = ui.asked(Asking::Edit);
    ui.library("an edit under way", |view| view.editing);

    // the frontend cannot show it (its page has left), so it answers cancelled: the edit ends with nothing to tell,
    // and the presets can be edited again
    ui.mark();
    ui.session.answer(Asking::Edit, serial, false);
    let answer = ui.edited(1);
    assert_eq!(
        (answer.problem, answer.message),
        (Some(Problem::Lockout), None)
    );
    ui.library("no edit under way", |view| !view.editing);
    // a second answer to the same question does nothing
    ui.mark();
    ui.session.answer(Asking::Edit, serial, true);
    ui.run_for(Duration::from_millis(200));
    let seen = &ui.seen[ui.since..];
    assert!(
        !seen
            .iter()
            .any(|event| matches!(event, Event::Presets(PresetsEvent::Edited { .. }))),
        "{seen:?}"
    );
}

#[test]
fn an_edit_question_is_withdrawn_when_its_preset_goes() {
    let bus = bus_with_keyboard(false);
    let mut ui = Frontend::start(&bus, Arc::new(FakeStore::default()), TempDir::new());
    let (id, block) = desk_with_keyboard(&mut ui);
    ui.mark();
    ui.session.edit_preset(block(1));
    ui.asked(Asking::Edit);
    ui.mark();
    ui.session.remove_preset(id);
    ui.withdrawn(Asking::Edit);
    assert_eq!(ui.edited(1).problem, Some(Problem::Lockout));
    ui.library("no edit under way", |view| !view.editing);
}

#[test]
fn a_port_template_that_blocks_the_keyboard_is_asked_and_ends_when_cancelled() {
    let bus = bus_with_keyboard(true);
    let store = Arc::new(FakeStore::with(&[(
        "saved-desk",
        "Desk",
        "allow id 046d:c31c\n",
    )]));
    let mut ui = Frontend::start(&bus, store, TempDir::new());
    ui.library("the saved preset, with Apply", |view| {
        view.can_apply && view.presets.is_saved("saved-desk")
    });
    ui.helper_known();
    ui.mark();
    ui.session.apply_preset("saved-desk".to_owned());
    assert!(ui.applied().is_done());
    ui.until("the ports with the active preset", |event| match event {
        Event::Ports(view) if view.preset.as_deref() == Some("Desk") => Some(()),
        _ => None,
    });

    // the keyboard's port: a block template there leaves no keyboard
    let port = crate::ports_view::tests::entry("a", &["1-1"]);
    ui.mark();
    let tag = ui.session.write_port_template(&port, Choice::Block);
    let (serial, question) = ui.asked(Asking::Template);
    let Message::LockoutTemplate { names } = &question.text else {
        panic!("{question:?}");
    };
    assert_eq!(
        question,
        Message::edit_lockout(
            Action::PortTemplate,
            false,
            RowText::Own(String::new()),
            names
        )
    );
    assert!(question.risky);

    ui.mark();
    ui.session.answer(Asking::Template, serial, false);
    let answer = ui.edited(tag);
    assert_eq!(
        (answer.problem, answer.message),
        (Some(Problem::Lockout), None)
    );
    ui.library("no edit under way", |view| !view.editing);
    assert_eq!(
        ui.live_rules(),
        ["allow id 046d:c31c"],
        "nothing was written"
    );
}

#[test]
fn an_apply_question_is_withdrawn_when_the_daemon_goes_or_the_preset_goes() {
    let bus = bus_with_keyboard(true);
    let store = Arc::new(FakeStore::with(&[(
        "saved-stick",
        "Stick only",
        "allow id 0781:5567\n",
    )]));
    let mut ui = Frontend::start(&bus, store, TempDir::new());
    ui.library("the saved presets, with Apply", |view| {
        view.can_apply && view.presets.is_saved("saved-stick")
    });
    ui.mark();
    ui.session.review_preset("saved-stick".to_owned());
    ui.asked(Asking::Apply);
    ui.mark();
    bus.stop();
    ui.withdrawn(Asking::Apply);

    ui.library("the daemon lost", |view| !view.connected);
    ui.mark();
    bus.start();
    ui.library("Apply again", |view| view.connected && view.can_apply);
    ui.mark();
    ui.session.review_preset("saved-stick".to_owned());
    ui.asked(Asking::Apply);
    ui.mark();
    ui.session.remove_preset("saved-stick".to_owned());
    ui.withdrawn(Asking::Apply);
}

#[test]
fn a_settle_question_is_withdrawn_when_the_interrupted_change_s_page_leaves() {
    let bus = bus_with_keyboard(true);
    let dir = TempDir::new();
    // the live rules are the old ones; finishing the change would leave the keyboard without a rule
    dir.journal()
        .write(&Journal {
            old: vec![rule("allow id 046d:c31c")],
            target: vec![rule("allow id 1234:5678")],
        })
        .unwrap();
    let mut ui = Frontend::start(&bus, Arc::new(FakeStore::default()), dir);
    ui.guide(Guide::Interrupted);
    ui.mark();
    ui.session.settle_interrupted(false);
    let (_, question) = ui.asked(Asking::Settle);
    assert!(question.risky);
    ui.mark();
    bus.stop();
    ui.withdrawn(Asking::Settle);
}

#[test]
fn an_edit_waiting_for_its_answer_is_dropped_when_the_services_thread_recovers() {
    let bus = bus_with_keyboard(false);
    let mut ui = Frontend::start(&bus, Arc::new(FakeStore::default()), TempDir::new());
    let (_, block) = desk_with_keyboard(&mut ui);
    ui.mark();
    ui.session.edit_preset(block(1));
    let (serial, _) = ui.asked(Asking::Edit);
    ui.library("an edit under way", |view| view.editing);

    ui.mark();
    ui.session.service(|_| panic!("a bug in a service"));
    ui.withdrawn(Asking::Edit);
    assert_eq!(ui.edited(1).problem, Some(Problem::Lockout));
    ui.library("no edit under way", |view| !view.editing);
    // the dropped question takes no answer
    ui.mark();
    ui.session.answer(Asking::Edit, serial, true);
    ui.run_for(Duration::from_millis(200));
    let seen = &ui.seen[ui.since..];
    assert!(
        !seen
            .iter()
            .any(|event| matches!(event, Event::Presets(PresetsEvent::Edited { .. }))),
        "{seen:?}"
    );
}
