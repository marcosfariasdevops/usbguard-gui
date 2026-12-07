//! What the session does about Paused and the screen lock, against the connection loop, the fake
//! daemon and a fake Helper that keeps the hold, with a clock the tests move by hand and nobody at
//! the keyboard.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use futures_channel::mpsc::{UnboundedSender, unbounded};
use futures_executor::LocalPool;
use futures_util::task::LocalSpawnExt;

use super::*;
use crate::connection::fake::FakeBus;
use crate::connection::run_from;
use crate::daemon::{Daemon, InsertedDevicePolicy, Parameter, PluggedDevice};
use crate::protect::HelperState;
use crate::protection::{Outcome, hold_for, values_of};

const START: u64 = 1_800_000_000;
const NONE: [Notice; 0] = [];

/// What the keeper was told of the Helper's state.
#[derive(PartialEq)]
enum Told {
    Nothing,
    State(Option<HelperState>),
}

/// The app: the loop, the keeper in its report callback, the Helper's state handed to it as each
/// `StateChanged` would, and a clock.
struct Rig {
    pool: LocalPool,
    bus: FakeBus,
    commands: UnboundedSender<Command>,
    keeper: Rc<RefCell<Keeper>>,
    notices: Rc<RefCell<Vec<Notice>>>,
    clock: Rc<Cell<u64>>,
    /// What the keeper was last told of the Helper's state, once it was told.
    told: Told,
    /// What the protection requests the tests made ended with.
    outcomes: Rc<RefCell<Vec<(u64, Outcome)>>>,
    next_ticket: u64,
}

impl Rig {
    fn start(bus: &FakeBus) -> Self {
        Self::start_with(bus, true)
    }

    /// [`Rig::start`] for an app that runs the background part (`background`), or one that only
    /// shows its window.
    fn start_with(bus: &FakeBus, background: bool) -> Self {
        let pool = LocalPool::new();
        let (commands, receiver) = unbounded();
        let mut kept = Keeper::new(commands.clone());
        assert_eq!(kept.background(background, START), NONE);
        let keeper = Rc::new(RefCell::new(kept));
        let notices = Rc::new(RefCell::new(Vec::new()));
        let outcomes = Rc::new(RefCell::new(Vec::new()));
        let clock = Rc::new(Cell::new(START));
        let (k, n, c, o, owned) = (
            Rc::clone(&keeper),
            Rc::clone(&notices),
            Rc::clone(&clock),
            Rc::clone(&outcomes),
            bus.clone(),
        );
        pool.spawner()
            .spawn_local(async move {
                run_from(&owned, receiver, None, |update| {
                    if let Update::Protected { request, outcome } = &update {
                        o.borrow_mut().push((request.ticket, outcome.clone()));
                    }
                    n.borrow_mut().extend(k.borrow_mut().hear(&update, c.get()));
                })
                .await;
            })
            .unwrap();
        let mut rig = Self {
            pool,
            bus: bus.clone(),
            commands,
            keeper,
            notices,
            clock,
            told: Told::Nothing,
            outcomes,
            next_ticket: 0,
        };
        rig.settle();
        rig
    }

    /// What the Helper's `ReadState` answers: nothing without a Helper.
    fn read_state(&self) -> Option<HelperState> {
        self.bus
            .bus()
            .helper
            .map(|_| self.bus.held.lock().unwrap().state.clone())
    }

    /// Lets the loop run, and tells the keeper of each change to the Helper's state, as the app's
    /// watcher does on `StateChanged`; acts on `Settle` as the app does.
    fn settle(&mut self) {
        loop {
            self.bus.held.lock().unwrap().now = self.clock.get();
            self.pool.run_until_stalled();
            let settles = self
                .notices
                .borrow()
                .iter()
                .filter(|n| **n == Notice::Settle)
                .count();
            if settles > 0 {
                self.notices.borrow_mut().retain(|n| *n != Notice::Settle);
                self.bus.held.lock().unwrap().settle();
            }
            let state = self.read_state();
            if self.told == Told::State(state.clone()) {
                break;
            }
            self.told = Told::State(state.clone());
            let notices = self
                .keeper
                .borrow_mut()
                .helper_state(state, self.clock.get());
            self.notices.borrow_mut().extend(notices);
        }
    }

    /// Sends a request the way the app does for a state the user chose.
    fn protect(&mut self, wanted: Wanted) {
        self.next_ticket += 1;
        self.commands
            .unbounded_send(Command::Protect(Request {
                ticket: self.next_ticket,
                wanted,
                confirmed: true,
                unattended: false,
                check_only: false,
            }))
            .unwrap();
        self.settle();
    }

    /// The user chooses Paused for `minutes`; `false` when it is not offered.
    fn pause(&mut self, minutes: u64) -> bool {
        self.next_ticket += 1;
        let command = self.keeper.borrow_mut().pause(self.next_ticket, minutes);
        let Some(command) = command else {
            return false;
        };
        self.commands.unbounded_send(command).unwrap();
        self.settle();
        true
    }

    /// The Helper's timer fires at the deadline, whether or not the app runs.
    fn timer(&mut self) {
        futures_executor::block_on(self.bus.root_helper().end()).unwrap();
        self.settle();
    }

    /// Whether the app's timer runs: as `Main.qml` says, while Paused or its grace period has a
    /// deadline, or a switch for the screen lock is to be asked again.
    fn ticking(&self) -> bool {
        let keeper = self.keeper.borrow();
        keeper.deadline().is_some() || keeper.block_at().is_some() || keeper.retry_at().is_some()
    }

    /// The timer fires, if it runs.
    fn tick(&mut self) {
        if self.ticking() {
            let notices = self.keeper.borrow_mut().tick(self.clock.get());
            self.notices.borrow_mut().extend(notices);
            self.settle();
        }
    }

    /// `seconds` go by, the timer firing once a second while it runs; none: it fires now.
    fn wait(&mut self, seconds: u64) {
        if seconds == 0 {
            self.tick();
        }
        for _ in 0..seconds {
            self.clock.set(self.clock.get() + 1);
            self.tick();
        }
    }

    /// The screen locks or unlocks, with the setting `enabled` or not.
    fn screen(&mut self, locked: bool, enabled: bool) {
        self.screen_unsettled(locked, enabled);
        self.settle();
    }

    /// As [`Rig::screen`], before the loop has done anything about it.
    fn screen_unsettled(&mut self, locked: bool, enabled: bool) {
        let notices = self
            .keeper
            .borrow_mut()
            .screen(locked, enabled, self.clock.get());
        self.notices.borrow_mut().extend(notices);
    }

    /// Asks the loop to allow `device`, as a device action does: the loop is busy with it when the
    /// next request comes, as while a password prompt waits.
    fn occupy(&self, device: DeviceHandle) {
        self.commands
            .unbounded_send(Command::Act(crate::devices::Request {
                ticket: 99,
                device,
                action: crate::devices::Action::Allow,
                confirmed: false,
            }))
            .unwrap();
    }

    /// The notices since the last call, without the requests to read the Helper's state again,
    /// which the rig answers on every change anyway.
    fn notices(&self) -> Vec<Notice> {
        std::mem::take(&mut *self.notices.borrow_mut())
            .into_iter()
            .filter(|n| *n != Notice::ReadState)
            .collect()
    }

    fn values(&self) -> Values {
        futures_executor::block_on(crate::connection::read_values(&self.bus.fake)).unwrap()
    }

    /// The Helper's hold.
    fn hold(&self) -> Option<Hold> {
        self.bus.held.lock().unwrap().state.hold.clone()
    }
}

fn paused_values() -> Values {
    Values {
        implicit: DeviceTarget::Allow,
        ..Values::DEFAULT
    }
}

fn locked_values() -> Values {
    Values {
        inserted: InsertedDevicePolicy::Block,
        ..Values::DEFAULT
    }
}

fn bus(helper: Option<bool>) -> FakeBus {
    let bus = FakeBus::new(true, true);
    bus.bus().helper = helper;
    bus
}

fn set(bus: &FakeBus, change: Parameter) {
    futures_executor::block_on(bus.fake.set_parameter(change)).unwrap();
}

fn set_paused(bus: &FakeBus) {
    set(bus, Parameter::ImplicitPolicyTarget(DeviceTarget::Allow));
}

fn ended(notices: &[Notice]) -> Option<(bool, Vec<DeviceHandle>)> {
    notices.iter().find_map(|n| match n {
        Notice::PausedEnded { late, let_in, .. } => Some((*late, let_in.clone())),
        _ => None,
    })
}

fn stick() -> PluggedDevice {
    let mut stick = PluggedDevice::new(0x2222, 0x0002, "Stick");
    stick.interfaces = vec![crate::rule::InterfaceType::Protocol(8, 6, 0x50)];
    stick
}

fn target(rig: &Rig, handle: DeviceHandle) -> Option<DeviceTarget> {
    futures_executor::block_on(
        rig.bus
            .fake
            .list_devices(&crate::rule::Rule::new(crate::rule::Target::Match)),
    )
    .unwrap()
    .into_iter()
    .find(|d| d.handle == handle)
    .map(|d| d.target)
}

/// Paused for five minutes, with `plug` plugged in meanwhile, up to the moment the Helper ends it.
fn let_in_then_end(rig: &mut Rig, plug: PluggedDevice) -> DeviceHandle {
    assert!(rig.pause(5));
    let handle = rig.bus.fake.plug(plug);
    rig.settle();
    rig.wait(300);
    rig.timer();
    handle
}

/// The `block_at` of the one `PausedEnded` in `notices`.
fn block_at(notices: &[Notice]) -> Option<u64> {
    notices
        .iter()
        .find_map(|n| match n {
            Notice::PausedEnded { block_at, .. } => Some(*block_at),
            _ => None,
        })
        .expect("Paused ended")
}

#[test]
fn paused_goes_through_the_helper_which_keeps_the_deadline() {
    let bus = bus(Some(true));
    let before = bus.fake.plug(PluggedDevice::new(0x1111, 0x0001, "Before"));
    let mut rig = Rig::start(&bus);
    rig.notices();
    assert!(rig.pause(5));
    assert_eq!(rig.values(), paused_values());
    assert_eq!(rig.keeper.borrow().deadline(), Some(START + 5 * 60));
    assert_eq!(rig.keeper.borrow().shown(), Some(Protection::Paused));
    assert!(rig.notices().contains(&Notice::Deadline(Some(START + 300))));
    let hold = rig.hold().expect("the Helper's hold");
    assert_eq!(values_of(&hold), Some(Values::DEFAULT));
    assert_eq!(hold.present, [before.0]);
}

#[test]
fn a_length_that_is_not_offered_gets_the_default() {
    let mut rig = Rig::start(&bus(Some(true)));
    assert!(rig.pause(7));
    assert_eq!(
        rig.keeper.borrow().deadline(),
        Some(START + PAUSE_DEFAULT * 60)
    );
}

#[test]
fn paused_leaves_locked_first() {
    let mut rig = Rig::start(&bus(Some(true)));
    rig.protect(Wanted::Locked);
    assert_eq!(rig.values(), locked_values());
    assert!(rig.pause(15));
    assert_eq!(rig.values(), paused_values());
    assert_eq!(
        rig.hold().as_ref().and_then(values_of),
        Some(Values::DEFAULT)
    );
}

#[test]
fn paused_is_offered_only_when_the_helper_can_keep_a_deadline() {
    let no_timer = bus(Some(true));
    no_timer.held.lock().unwrap().state.can_pause = false;
    let mut rig = Rig::start(&no_timer);
    assert!(!rig.keeper.borrow().can_pause());
    assert!(!rig.pause(5));
    assert_eq!(rig.values(), Values::DEFAULT);
    let mut rig = Rig::start(&bus(None));
    assert!(!rig.keeper.borrow().can_pause());
    assert!(!rig.pause(5));
    assert_eq!(rig.values(), Values::DEFAULT);
}

#[test]
fn a_paused_the_helper_refuses_changes_nothing_and_is_reported() {
    let mut rig = Rig::start(&bus(Some(false)));
    assert!(rig.pause(5));
    assert_eq!(rig.values(), Values::DEFAULT);
    assert_eq!(rig.keeper.borrow().deadline(), None);
    assert_eq!(
        rig.outcomes.borrow().last(),
        Some(&(1, Outcome::Failed(Error::NotAuthorized)))
    );
}

#[test]
fn the_session_never_ends_paused_the_helper_does() {
    let mut rig = Rig::start(&bus(Some(true)));
    assert!(rig.pause(5));
    rig.notices();
    rig.wait(600);
    assert_eq!(rig.values(), paused_values(), "no clock in the session");
    assert_eq!(rig.notices(), NONE);
    rig.timer();
    assert_eq!(rig.values(), Values::DEFAULT);
    let notices = rig.notices();
    assert_eq!(ended(&notices), Some((false, Vec::new())));
    assert!(notices.contains(&Notice::Deadline(None)));
    assert_eq!(rig.hold(), None, "settled: nothing was let in");
}

#[test]
fn devices_let_in_while_paused_are_listed_when_it_ends() {
    let bus = bus(Some(true));
    let before = bus.fake.plug(PluggedDevice::new(0x1111, 0x0001, "Before"));
    let mut rig = Rig::start(&bus);
    assert!(rig.pause(5));
    rig.notices();
    let stick = rig
        .bus
        .fake
        .plug(PluggedDevice::new(0x2222, 0x0002, "Stick"));
    rig.settle();
    assert_eq!(rig.notices(), [Notice::LetIn(stick)]);
    rig.timer();
    let notices = rig.notices();
    assert_eq!(ended(&notices), Some((false, vec![stick])));
    assert!(!ended(&notices).unwrap().1.contains(&before));
    // and the stick stays allowed: ending Paused changes what happens to the next device only
    assert_eq!(target(&rig, stick), Some(DeviceTarget::Allow));
}

#[test]
fn a_device_plugged_in_while_protected_is_not_let_in() {
    let mut rig = Rig::start(&bus(Some(true)));
    rig.notices();
    let _stick = rig
        .bus
        .fake
        .plug(PluggedDevice::new(0x2222, 0x0002, "Stick"));
    rig.settle();
    assert_eq!(rig.notices(), NONE);
}

#[test]
fn protected_chosen_by_hand_ends_paused_and_lists_what_came_in() {
    let mut rig = Rig::start(&bus(Some(true)));
    assert!(rig.pause(60));
    let stick = rig.bus.fake.plug(stick());
    rig.settle();
    rig.notices();
    rig.protect(Wanted::Protected);
    assert_eq!(rig.values(), Values::DEFAULT);
    assert_eq!(ended(&rig.notices()), Some((false, vec![stick])));
    assert!(
        rig.hold().is_some_and(|h| h.ended.is_some()),
        "until the block"
    );
}

#[test]
fn an_allowing_state_with_no_hold_is_custom_and_left_alone() {
    let admin = bus(Some(true));
    set_paused(&admin);
    let mut rig = Rig::start(&admin);
    assert_eq!(rig.keeper.borrow().shown(), Some(Protection::Custom));
    assert_eq!(rig.keeper.borrow().deadline(), None);
    rig.screen(true, false);
    rig.wait(PAUSE_DEFAULT * 60 * 2);
    assert_eq!(
        rig.values(),
        paused_values(),
        "there is nothing to go back to"
    );
    assert_eq!(rig.notices(), NONE);
    // made elsewhere while the app runs: the same
    let elsewhere = bus(Some(true));
    let mut rig = Rig::start(&elsewhere);
    set_paused(&elsewhere);
    rig.settle();
    assert_eq!(rig.keeper.borrow().shown(), Some(Protection::Custom));
    assert_eq!(rig.keeper.borrow().deadline(), None);
}

#[test]
fn a_paused_found_at_start_is_judged_by_the_helpers_baseline() {
    let bus = bus(Some(true));
    futures_executor::block_on(crate::protect::Tightener::pause(&bus.root_helper(), 15)).unwrap();
    let mut rig = Rig::start(&bus);
    assert_eq!(rig.keeper.borrow().shown(), Some(Protection::Paused));
    assert_eq!(rig.keeper.borrow().deadline(), Some(15 * 60));
    rig.protect(Wanted::Protected);
    assert_eq!(rig.values(), Values::DEFAULT);
    assert_eq!(rig.keeper.borrow().shown(), Some(Protection::Protected));
}

#[test]
fn a_locked_baseline_is_kept_when_paused_ends() {
    let bus = bus(Some(true));
    set(
        &bus,
        Parameter::InsertedDevicePolicy(InsertedDevicePolicy::Reject),
    );
    let mut rig = Rig::start(&bus);
    assert!(rig.pause(5));
    rig.timer();
    assert_eq!(
        rig.values(),
        Values {
            inserted: InsertedDevicePolicy::Reject,
            implicit: DeviceTarget::Block
        }
    );
}

#[test]
fn devices_let_in_while_paused_are_blocked_after_the_grace_period_then_settled() {
    let mut rig = Rig::start(&bus(Some(true)));
    let stick = let_in_then_end(&mut rig, stick());
    let end = rig.clock.get();
    assert_eq!(
        block_at(&rig.notices()),
        Some(end + GRACE_SECONDS),
        "the user is told when"
    );
    assert!(rig.hold().is_some_and(|h| h.ended.is_some()));
    rig.wait(GRACE_SECONDS - 1);
    assert_eq!(target(&rig, stick), Some(DeviceTarget::Allow));
    assert_eq!(rig.notices(), NONE);
    rig.wait(1);
    assert_eq!(target(&rig, stick), Some(DeviceTarget::Block));
    assert_eq!(
        rig.notices(),
        [Notice::LetInBlocked(vec![(stick, LetIn::Blocked)])]
    );
    assert_eq!(rig.hold(), None, "settled");
    rig.wait(GRACE_SECONDS);
    assert_eq!(rig.notices(), NONE, "once");
}

#[test]
fn a_block_answered_busy_is_asked_again_as_the_other_change_ends() {
    let mut rig = Rig::start(&bus(Some(true)));
    let other = rig
        .bus
        .fake
        .plug(PluggedDevice::new(0x1234, 0x5678, "Other"));
    rig.settle();
    let stick = let_in_then_end(&mut rig, stick());
    rig.notices();
    rig.wait(GRACE_SECONDS - 1);
    rig.bus
        .fake
        .hold_next(crate::daemon::Call::ApplyDevicePolicy);
    rig.occupy(other);
    rig.wait(1);
    assert_eq!(
        target(&rig, stick),
        Some(DeviceTarget::Allow),
        "busy: not blocked yet"
    );
    rig.bus.fake.release();
    rig.settle();
    // the clock has not moved and no timer fired: the end of the other change brought it
    assert_eq!(target(&rig, stick), Some(DeviceTarget::Block));
    assert_eq!(
        rig.notices(),
        [Notice::LetInBlocked(vec![(stick, LetIn::Blocked)])]
    );
    assert_eq!(rig.hold(), None, "settled");
}

#[test]
fn a_block_that_met_a_new_paused_is_not_sent_again_as_that_paused_begins() {
    let mut rig = Rig::start(&bus(Some(true)));
    let stick = let_in_then_end(&mut rig, stick());
    rig.notices();
    rig.wait(GRACE_SECONDS - 1);
    // the user chooses Paused again, and its prompt is open as the grace period ends
    rig.bus.fake.hold_next(crate::daemon::Call::SetParameter);
    let answered = rig.outcomes.borrow().len();
    rig.next_ticket += 1;
    let command = rig
        .keeper
        .borrow_mut()
        .pause(rig.next_ticket, 5)
        .expect("Paused is offered");
    rig.commands.unbounded_send(command).unwrap();
    rig.wait(1);
    assert_eq!(
        rig.outcomes.borrow().len(),
        answered,
        "Paused still waits; the block met it"
    );
    rig.bus.fake.release();
    rig.settle();
    assert_eq!(rig.values(), paused_values());
    assert_eq!(target(&rig, stick), Some(DeviceTarget::Allow));
    assert!(
        !rig.notices()
            .iter()
            .any(|n| matches!(n, Notice::LetInBlocked(_))),
        "the new Paused dropped the block"
    );
    assert_eq!(rig.keeper.borrow().block_at(), None);
}

#[test]
fn a_device_allowed_always_in_the_grace_period_stays() {
    let mut rig = Rig::start(&bus(Some(true)));
    let stick = let_in_then_end(&mut rig, stick());
    futures_executor::block_on(
        rig.bus
            .fake
            .apply_device_policy(stick, DeviceTarget::Allow, true),
    )
    .unwrap();
    rig.settle();
    rig.notices();
    rig.wait(GRACE_SECONDS);
    assert_eq!(target(&rig, stick), Some(DeviceTarget::Allow));
    assert_eq!(
        rig.notices(),
        [Notice::LetInBlocked(vec![(stick, LetIn::Settled)])]
    );
}

#[test]
fn the_last_keyboard_is_kept_and_the_user_is_told() {
    let mut rig = Rig::start(&bus(Some(true)));
    let keyboard = let_in_then_end(&mut rig, PluggedDevice::new(0x3333, 0x0003, "Keyboard"));
    rig.notices();
    rig.wait(GRACE_SECONDS);
    assert_eq!(target(&rig, keyboard), Some(DeviceTarget::Allow));
    assert_eq!(
        rig.notices(),
        [Notice::LetInBlocked(vec![(keyboard, LetIn::LastInput)])]
    );
}

#[test]
fn a_keyboard_is_blocked_when_another_input_remains() {
    let bus = bus(Some(true));
    bus.bus().other_inputs = 1;
    let mut rig = Rig::start(&bus);
    let keyboard = let_in_then_end(&mut rig, PluggedDevice::new(0x3333, 0x0003, "Keyboard"));
    rig.wait(GRACE_SECONDS);
    assert_eq!(target(&rig, keyboard), Some(DeviceTarget::Block));
}

#[test]
fn paused_again_in_the_grace_period_blocks_nothing_and_keeps_the_list() {
    let bus = bus(Some(true));
    let before = bus.fake.plug(PluggedDevice::new(0x1111, 0x0001, "Before"));
    let mut rig = Rig::start(&bus);
    let stick = let_in_then_end(&mut rig, stick());
    assert!(rig.pause(5));
    rig.notices();
    rig.wait(GRACE_SECONDS);
    assert_eq!(target(&rig, stick), Some(DeviceTarget::Allow));
    assert!(
        !rig.notices()
            .iter()
            .any(|n| matches!(n, Notice::LetInBlocked(_)))
    );
    assert_eq!(rig.hold().map(|h| h.present), Some(vec![before.0]));
    rig.timer();
    assert_eq!(ended(&rig.notices()), Some((false, vec![stick])));
}

#[test]
fn a_paused_that_ended_while_no_frontend_ran_is_offered_and_blocked_once() {
    let bus = bus(Some(true));
    let before = bus.fake.plug(PluggedDevice::new(0x1111, 0x0001, "Before"));
    let helper = bus.root_helper();
    futures_executor::block_on(crate::protect::Tightener::pause(&helper, 5)).unwrap();
    let stick = bus.fake.plug(stick());
    futures_executor::block_on(helper.end()).unwrap();
    let mut rig = Rig::start(&bus);
    let notices = rig.notices();
    assert_eq!(ended(&notices), Some((true, vec![stick])));
    assert!(!ended(&notices).unwrap().1.contains(&before));
    assert_eq!(
        block_at(&notices),
        Some(START + GRACE_SECONDS),
        "counted from now"
    );
    rig.wait(GRACE_SECONDS);
    assert_eq!(target(&rig, stick), Some(DeviceTarget::Block));
    assert_eq!(
        rig.notices(),
        [Notice::LetInBlocked(vec![(stick, LetIn::Blocked)])]
    );
    assert_eq!(rig.hold(), None, "settled");
    let rig = Rig::start(&bus);
    assert_eq!(rig.notices(), NONE, "once");
}

#[test]
fn only_the_app_that_runs_the_background_part_blocks_what_paused_let_in() {
    let bus = bus(Some(true));
    let helper = bus.root_helper();
    futures_executor::block_on(crate::protect::Tightener::pause(&helper, 5)).unwrap();
    let stick = bus.fake.plug(stick());
    futures_executor::block_on(helper.end()).unwrap();
    let mut rig = Rig::start_with(&bus, false);
    assert_eq!(ended(&rig.notices()), None);
    rig.wait(GRACE_SECONDS * 2);
    assert_eq!(target(&rig, stick), Some(DeviceTarget::Allow));
    assert!(
        rig.hold().is_some(),
        "left for the app that runs the background part"
    );

    // it takes the background part over: the ended hold is dealt with as at a start
    let now = rig.clock.get();
    let notices = rig.keeper.borrow_mut().background(true, now);
    rig.notices.borrow_mut().extend(notices);
    rig.settle();
    let notices = rig.notices();
    assert_eq!(ended(&notices), Some((true, vec![stick])));
    assert_eq!(
        block_at(&notices),
        Some(now + GRACE_SECONDS),
        "counted from now"
    );
    rig.wait(GRACE_SECONDS);
    assert_eq!(target(&rig, stick), Some(DeviceTarget::Block));
    assert_eq!(rig.hold(), None, "settled");
}

#[test]
fn a_paused_that_ended_unseen_and_let_nothing_in_is_settled_quietly() {
    let bus = bus(Some(true));
    let helper = bus.root_helper();
    futures_executor::block_on(crate::protect::Tightener::pause(&helper, 5)).unwrap();
    futures_executor::block_on(helper.end()).unwrap();
    let rig = Rig::start(&bus);
    assert_eq!(rig.notices(), NONE);
    assert_eq!(rig.hold(), None);
}

#[test]
fn an_end_that_failed_shows_the_error_and_blocks_nothing() {
    let bus = bus(Some(true));
    let helper = bus.root_helper();
    futures_executor::block_on(crate::protect::Tightener::pause(&helper, 5)).unwrap();
    let stick = bus.fake.plug(stick());
    if let Some(hold) = bus.held.lock().unwrap().state.hold.as_mut() {
        hold.end_failed = true;
    }
    let mut rig = Rig::start(&bus);
    assert!(rig.keeper.borrow().end_failed());
    rig.wait(GRACE_SECONDS * 2);
    assert_eq!(target(&rig, stick), Some(DeviceTarget::Allow));
    assert_eq!(ended(&rig.notices()), None);
    // the Helper's retry succeeds
    rig.timer();
    assert!(!rig.keeper.borrow().end_failed());
    assert_eq!(ended(&rig.notices()), Some((false, vec![stick])));
}

#[test]
fn without_the_helper_nothing_is_offered_or_blocked() {
    let bus = bus(None);
    let mut rig = Rig::start(&bus);
    assert!(!rig.pause(5));
    set_paused(&bus);
    let stick = rig.bus.fake.plug(stick());
    rig.settle();
    rig.notices();
    // Paused ended some other way, with the daemon's own prompt
    set(&bus, Parameter::ImplicitPolicyTarget(DeviceTarget::Block));
    rig.settle();
    rig.wait(GRACE_SECONDS);
    assert_eq!(target(&rig, stick), Some(DeviceTarget::Allow));
    assert_eq!(rig.notices(), NONE);
}

#[test]
fn the_screen_lock_switches_to_locked_and_back_with_nobody_there() {
    let mut rig = Rig::start(&bus(Some(true)));
    rig.screen(true, true);
    assert_eq!(rig.values(), locked_values());
    assert!(rig.hold().is_some_and(|h| h.screen_lock));
    rig.notices();
    let stick = rig.bus.fake.plug(stick());
    rig.settle();
    assert_eq!(target(&rig, stick), Some(DeviceTarget::Block));
    rig.screen(false, true);
    assert_eq!(rig.values(), Values::DEFAULT);
    assert!(rig.notices().contains(&Notice::Unlocked {
        blocked: vec![stick]
    }));
    assert_eq!(rig.hold(), None);
}

#[test]
fn the_screen_lock_changes_nothing_while_the_setting_is_off_or_without_the_helper() {
    let mut rig = Rig::start(&bus(Some(true)));
    rig.screen(true, false);
    assert_eq!(rig.values(), Values::DEFAULT);
    let mut rig = Rig::start(&bus(None));
    rig.screen(true, true);
    assert_eq!(rig.values(), Values::DEFAULT);
    assert_eq!(rig.hold(), None);
}

#[test]
fn turning_the_setting_off_releases_the_screen_lock_hold_while_the_screen_is_locked() {
    // the way out of a lock kept after its source went away (ADR 0029)
    let mut rig = Rig::start(&bus(Some(true)));
    rig.screen(true, true);
    assert_eq!(rig.values(), locked_values());
    assert!(rig.hold().is_some_and(|h| h.screen_lock));
    rig.notices();
    rig.screen(true, false);
    assert_eq!(rig.values(), Values::DEFAULT);
    assert_eq!(rig.hold(), None);
}

#[test]
fn a_locked_chosen_by_hand_stays_after_unlock() {
    let bus = bus(Some(true));
    let mut rig = Rig::start(&bus);
    set(
        &bus,
        Parameter::InsertedDevicePolicy(InsertedDevicePolicy::Block),
    );
    rig.settle();
    rig.screen(true, true);
    rig.screen(false, true);
    assert_eq!(rig.values(), locked_values());
    assert_eq!(rig.hold(), None);
}

#[test]
fn the_screen_lock_ends_paused_and_unlock_goes_back_to_protected() {
    let mut rig = Rig::start(&bus(Some(true)));
    assert!(rig.pause(60));
    let stick = rig.bus.fake.plug(stick());
    rig.settle();
    rig.notices();
    rig.screen(true, true);
    assert_eq!(rig.values(), locked_values());
    assert_eq!(ended(&rig.notices()), Some((false, vec![stick])));
    let hold = rig.hold().expect("the screen lock's hold");
    assert!(hold.screen_lock);
    assert_eq!(hold.paused_until, None);
    // the grace period runs out behind the lock screen
    rig.wait(GRACE_SECONDS);
    assert_eq!(target(&rig, stick), Some(DeviceTarget::Block));
    rig.screen(false, true);
    assert_eq!(rig.values(), Values::DEFAULT);
    assert_eq!(rig.hold(), None);
}

#[test]
fn the_screen_lock_ends_paused_with_the_helper_even_with_the_setting_off() {
    let mut rig = Rig::start(&bus(Some(true)));
    assert!(rig.pause(60));
    rig.notices();
    rig.screen(true, false);
    assert_eq!(rig.values(), Values::DEFAULT, "Protected, not Locked");
    assert_eq!(ended(&rig.notices()), Some((false, Vec::new())));
    assert_eq!(rig.hold(), None);
    rig.screen(false, false);
    assert_eq!(rig.values(), Values::DEFAULT);
}

#[test]
fn an_end_at_the_screen_lock_that_fails_is_told_and_tried_again() {
    let bus = bus(Some(true));
    let mut rig = Rig::start(&bus);
    assert!(rig.pause(60));
    rig.notices();
    bus.bus().helper = Some(false);
    // the loop holds the helper it connected with: connect again to meet the refusing one
    rig.commands.unbounded_send(Command::Retry).unwrap();
    rig.settle();
    rig.notices();
    rig.screen(true, false);
    assert_eq!(rig.values(), paused_values());
    assert_eq!(
        rig.notices(),
        [Notice::EndFailed(Outcome::Failed(Error::NotAuthorized))]
    );
    rig.wait(RETRY_SECONDS - 1);
    assert_eq!(rig.notices(), NONE, "no new attempt yet");
    rig.wait(1);
    assert_eq!(
        rig.notices(),
        [Notice::EndFailed(Outcome::Failed(Error::NotAuthorized))]
    );
}

#[test]
fn a_failed_switch_is_told_and_tried_again() {
    let mut rig = Rig::start(&bus(Some(false)));
    rig.notices();
    rig.screen(true, true);
    assert_eq!(rig.values(), Values::DEFAULT);
    assert_eq!(
        rig.notices(),
        [Notice::ScreenFailed {
            locking: true,
            outcome: Outcome::Failed(Error::NotAuthorized)
        }]
    );
    rig.wait(RETRY_SECONDS - 1);
    assert_eq!(rig.notices(), NONE);
    rig.wait(1);
    assert_eq!(rig.notices().len(), 1, "tried again");
}

#[test]
fn a_lock_answered_busy_is_tried_again() {
    let mut rig = Rig::start(&bus(Some(true)));
    let stick = rig.bus.fake.plug(stick());
    rig.settle();
    rig.bus
        .fake
        .hold_next(crate::daemon::Call::ApplyDevicePolicy);
    rig.occupy(stick);
    rig.screen(true, true);
    assert_eq!(rig.values(), Values::DEFAULT, "busy: nothing changed yet");
    assert_eq!(rig.keeper.borrow().retry_at(), Some(START + 2));
    rig.wait(2);
    assert_eq!(rig.values(), Values::DEFAULT, "busy again: still nothing");
    assert_eq!(rig.keeper.borrow().retry_at(), Some(START + 4));
    rig.bus.fake.release();
    rig.wait(2);
    assert_eq!(rig.values(), locked_values());
    assert!(rig.hold().is_some_and(|h| h.screen_lock));
    assert_eq!(rig.keeper.borrow().retry_at(), None);
}

#[test]
fn a_lock_answered_busy_is_asked_again_as_the_other_change_ends() {
    let mut rig = Rig::start(&bus(Some(true)));
    let stick = rig.bus.fake.plug(stick());
    rig.settle();
    rig.bus
        .fake
        .hold_next(crate::daemon::Call::ApplyDevicePolicy);
    rig.occupy(stick);
    rig.screen(true, true);
    assert_eq!(rig.values(), Values::DEFAULT, "busy: nothing changed yet");
    rig.bus.fake.release();
    rig.settle();
    // the clock has not moved and no timer fired: the end of the other change brought it
    assert_eq!(rig.values(), locked_values());
    assert!(rig.hold().is_some_and(|h| h.screen_lock));
    assert_eq!(rig.keeper.borrow().retry_at(), None);
}

#[test]
fn an_end_of_paused_answered_busy_is_asked_again_as_the_other_change_ends() {
    let mut rig = Rig::start(&bus(Some(true)));
    let stick = rig.bus.fake.plug(stick());
    assert!(rig.pause(60));
    rig.bus
        .fake
        .hold_next(crate::daemon::Call::ApplyDevicePolicy);
    rig.occupy(stick);
    rig.screen(true, false);
    assert_eq!(rig.values(), paused_values(), "busy: nothing changed yet");
    rig.bus.fake.release();
    rig.settle();
    assert_eq!(rig.values(), Values::DEFAULT);
}

#[test]
fn the_end_of_another_change_does_not_shorten_the_wait_after_a_failed_switch() {
    let mut rig = Rig::start(&bus(Some(false)));
    let stick = rig.bus.fake.plug(stick());
    rig.settle();
    rig.notices();
    rig.screen(true, true);
    assert_eq!(rig.notices().len(), 1, "the switch failed");
    rig.occupy(stick);
    rig.settle();
    assert_eq!(
        rig.notices(),
        NONE,
        "not tried again as the device change ended"
    );
    assert_eq!(rig.keeper.borrow().retry_at(), Some(START + RETRY_SECONDS));
}

#[test]
fn a_change_ended_by_the_daemon_going_away_leaves_the_lock_to_the_clock() {
    let mut rig = Rig::start(&bus(Some(true)));
    let stick = rig.bus.fake.plug(stick());
    rig.settle();
    rig.notices();
    rig.bus
        .fake
        .hold_next(crate::daemon::Call::ApplyDevicePolicy);
    rig.occupy(stick);
    rig.screen(true, true);
    assert_eq!(rig.values(), Values::DEFAULT, "busy: nothing changed yet");
    rig.bus.stop();
    rig.settle();
    // asked again as the device change ended, the lock would only have failed
    assert!(
        !rig.notices()
            .iter()
            .any(|n| matches!(n, Notice::ScreenFailed { .. }))
    );
    assert_ne!(rig.keeper.borrow().retry_at(), Some(START + RETRY_SECONDS));
}

#[test]
fn an_unlock_answered_busy_is_tried_again() {
    let mut rig = Rig::start(&bus(Some(true)));
    let stick = rig.bus.fake.plug(stick());
    rig.settle();
    rig.screen(true, true);
    assert_eq!(rig.values(), locked_values());
    rig.notices();
    rig.bus
        .fake
        .hold_next(crate::daemon::Call::ApplyDevicePolicy);
    rig.occupy(stick);
    rig.screen(false, true);
    assert_eq!(rig.values(), locked_values(), "busy: nothing changed yet");
    assert_eq!(rig.keeper.borrow().retry_at(), Some(START + 2));
    rig.wait(2);
    assert_eq!(rig.values(), locked_values(), "busy again: still nothing");
    assert_eq!(rig.keeper.borrow().retry_at(), Some(START + 4));
    rig.bus.fake.release();
    rig.wait(2);
    assert_eq!(rig.values(), Values::DEFAULT);
    assert_eq!(rig.hold(), None);
    assert_eq!(rig.keeper.borrow().retry_at(), None);
}

#[test]
fn an_unlock_answered_busy_is_asked_again_as_the_other_change_ends() {
    let mut rig = Rig::start(&bus(Some(true)));
    let stick = rig.bus.fake.plug(stick());
    rig.settle();
    rig.screen(true, true);
    assert_eq!(rig.values(), locked_values());
    rig.notices();
    rig.bus
        .fake
        .hold_next(crate::daemon::Call::ApplyDevicePolicy);
    rig.occupy(stick);
    rig.screen(false, true);
    assert_eq!(rig.values(), locked_values(), "busy: nothing changed yet");
    rig.bus.fake.release();
    rig.settle();
    assert_eq!(rig.values(), Values::DEFAULT);
    assert!(
        rig.notices()
            .iter()
            .any(|n| matches!(n, Notice::Unlocked { .. }))
    );
    assert_eq!(rig.hold(), None);
}

#[test]
fn an_unlock_that_fails_is_told_and_tried_again() {
    let mut rig = Rig::start(&bus(Some(true)));
    rig.screen(true, true);
    rig.notices();
    rig.bus.fake.fail_next(
        crate::daemon::Call::SetParameter,
        crate::daemon::Failure::PolkitDenied,
    );
    rig.screen(false, true);
    assert_eq!(rig.values(), locked_values());
    assert!(
        rig.notices()
            .iter()
            .any(|n| matches!(n, Notice::ScreenFailed { locking: false, .. }))
    );
    rig.wait(RETRY_SECONDS);
    assert_eq!(rig.values(), Values::DEFAULT);
    assert_eq!(rig.hold(), None);
}

#[test]
fn an_unlock_while_the_lock_is_asked_goes_back() {
    let mut rig = Rig::start(&bus(Some(true)));
    rig.screen_unsettled(true, true);
    rig.screen_unsettled(false, true);
    rig.settle();
    assert_eq!(rig.values(), Values::DEFAULT);
    assert_eq!(rig.hold(), None);
}

#[test]
fn a_switch_waits_for_the_helpers_state_before_the_next_one() {
    let (commands, mut receiver) = unbounded();
    let mut keeper = Keeper::new(commands);
    let mut asked = || {
        std::iter::from_fn(|| receiver.try_recv().ok())
            .filter_map(|command| match command {
                Command::Helper { request, call } => Some((request, call)),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let reported = |now| Update::Protection {
        now,
        baseline: Values::DEFAULT,
        helper: true,
    };
    keeper.hear(&reported(Values::DEFAULT), START);
    keeper.helper_state(Some(HelperState::default()), START);
    keeper.screen(true, true, START);
    let [(lock, call)]: [(Request, HelperCall); 1] =
        asked().try_into().expect("Locked is asked for");
    assert_eq!(call, HelperCall::LockForScreen);
    keeper.screen(false, true, START);
    keeper.hear(&reported(locked_values()), START);
    let notices = keeper.hear(
        &Update::Protected {
            request: lock,
            outcome: Outcome::Done,
        },
        START,
    );
    assert!(notices.contains(&Notice::ReadState));
    assert_eq!(
        asked(),
        [],
        "the hold is not judged before the Helper is read"
    );
    let held = HelperState {
        hold: Some(hold_for(Values::DEFAULT, None, true)),
        ..HelperState::default()
    };
    keeper.helper_state(Some(held.clone()), START);
    let [(unlock, call)]: [(Request, HelperCall); 1] = asked().try_into().expect("back at once");
    assert_eq!(call, HelperCall::UnlockForScreen);
    keeper.hear(&reported(Values::DEFAULT), START);
    keeper.hear(
        &Update::Protected {
            request: unlock,
            outcome: Outcome::Done,
        },
        START,
    );
    // a state read before the unlock still shows the hold: not asked twice
    keeper.helper_state(Some(held), START);
    keeper.helper_state(Some(HelperState::default()), START);
    assert_eq!(asked(), []);
}

/// `org.usbguard1` gets a new owner. The fake keeps its values, as the daemon does when only
/// usbguard-dbus restarted.
fn new_bridge(rig: &mut Rig) {
    rig.bus.stop();
    rig.bus.start();
    rig.settle();
}

#[test]
fn a_new_bridge_keeps_paused_and_its_deadline() {
    let mut rig = Rig::start(&bus(Some(true)));
    assert!(rig.pause(5));
    new_bridge(&mut rig);
    assert_eq!(rig.values(), paused_values());
    assert_eq!(rig.keeper.borrow().deadline(), Some(START + 300));
    assert_eq!(
        rig.keeper.borrow().shown(),
        Some(Protection::Paused),
        "still read as Paused"
    );
    rig.notices();
    rig.timer();
    assert_eq!(rig.values(), Values::DEFAULT);
    assert_eq!(ended(&rig.notices()), Some((false, Vec::new())));
}

#[test]
fn a_new_bridge_keeps_the_screen_lock_hold() {
    let mut rig = Rig::start(&bus(Some(true)));
    rig.screen(true, true);
    assert_eq!(rig.values(), locked_values());
    new_bridge(&mut rig);
    assert_eq!(rig.keeper.borrow().shown(), Some(Protection::Locked));
    rig.screen(false, true);
    assert_eq!(rig.values(), Values::DEFAULT);
    assert_eq!(rig.hold(), None);
}

#[test]
fn a_hold_the_helper_drops_leaves_nothing_to_end_or_block() {
    let mut rig = Rig::start(&bus(Some(true)));
    assert!(rig.pause(5));
    let _stick = rig.bus.fake.plug(stick());
    rig.settle();
    rig.bus.stop();
    rig.bus.fake.start();
    set(
        &rig.bus,
        Parameter::ImplicitPolicyTarget(DeviceTarget::Block),
    );
    // the daemon restarted with its configuration: the Helper finds the hold stale
    rig.bus.held.lock().unwrap().state.hold = None;
    rig.bus.start();
    rig.settle();
    assert_eq!(rig.keeper.borrow().deadline(), None);
    rig.notices();
    rig.wait(GRACE_SECONDS);
    assert_eq!(rig.notices(), NONE);
    assert_eq!(rig.values(), Values::DEFAULT);
    assert!(rig.hold().is_none());
}
