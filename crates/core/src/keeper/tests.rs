//! Paused ends on its own, against the connection loop and the fake daemon, with a clock the tests
//! move by hand and nobody at the keyboard.

use std::cell::{Cell, RefCell};
use std::fs;
use std::path::PathBuf;
use std::rc::Rc;

use futures_channel::mpsc::{UnboundedSender, unbounded};
use futures_executor::LocalPool;
use futures_util::task::LocalSpawnExt;

use super::*;
use crate::connection::run_from;
use crate::connection::tests::{FakeHelper, TestBus};
use crate::daemon::{Daemon, InsertedDevicePolicy, PluggedDevice};
use crate::protection::Outcome;
use crate::store::{STATE_FILE, parse};

const START: u64 = 1_800_000_000;
const NONE: [Notice; 0] = [];

/// A directory of its own under the system's temporary directory, removed when dropped.
struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("usbguard-gui-keeper-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn file(&self) -> PathBuf {
        self.0.join(STATE_FILE)
    }

    /// The hold on disk.
    fn stored(&self) -> Option<Hold> {
        let text = fs::read_to_string(self.file()).ok()?;
        parse::<State>(&text).unwrap().hold
    }

    fn store(&self, hold: &Hold) {
        let mut file = File::<State>::open(Some(self.file()));
        file.save(State {
            hold: Some(hold.clone()),
            ..State::default()
        })
        .unwrap();
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The app: the loop, the keeper in its report callback, and a clock.
struct Rig {
    pool: LocalPool,
    bus: TestBus,
    commands: UnboundedSender<Command>,
    keeper: Rc<RefCell<Keeper>>,
    notices: Rc<RefCell<Vec<Notice>>>,
    clock: Rc<Cell<u64>>,
    next_ticket: u64,
}

impl Rig {
    fn start(bus: &TestBus, dir: &Dir) -> Self {
        let mut pool = LocalPool::new();
        let (commands, receiver) = unbounded();
        let keeper = Rc::new(RefCell::new(Keeper::new(
            File::open(Some(dir.file())),
            commands.clone(),
        )));
        let hold = keeper.borrow().hold().cloned();
        let notices = Rc::new(RefCell::new(Vec::new()));
        let clock = Rc::new(Cell::new(START));
        let (k, n, c, owned) = (
            Rc::clone(&keeper),
            Rc::clone(&notices),
            Rc::clone(&clock),
            bus.clone(),
        );
        pool.spawner()
            .spawn_local(async move {
                run_from(&owned, receiver, hold, |update| {
                    n.borrow_mut().extend(k.borrow_mut().hear(&update, c.get()));
                })
                .await;
            })
            .unwrap();
        pool.run_until_stalled();
        Self {
            pool,
            bus: bus.clone(),
            commands,
            keeper,
            notices,
            clock,
            next_ticket: 0,
        }
    }

    fn settle(&mut self) {
        self.pool.run_until_stalled();
    }

    /// The user chooses Paused for `minutes`.
    fn pause(&mut self, minutes: u64) {
        self.next_ticket += 1;
        let command = self
            .keeper
            .borrow_mut()
            .pause(self.next_ticket, minutes)
            .unwrap();
        self.commands.unbounded_send(command).unwrap();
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

    fn notices(&self) -> Vec<Notice> {
        std::mem::take(&mut *self.notices.borrow_mut())
    }

    fn values(&self) -> Values {
        let Parameter::InsertedDevicePolicy(inserted) = futures_executor::block_on(
            self.bus
                .fake
                .get_parameter(crate::daemon::ParameterName::InsertedDevicePolicy),
        )
        .unwrap() else {
            unreachable!()
        };
        let Parameter::ImplicitPolicyTarget(implicit) = futures_executor::block_on(
            self.bus
                .fake
                .get_parameter(crate::daemon::ParameterName::ImplicitPolicyTarget),
        )
        .unwrap() else {
            unreachable!()
        };
        Values { inserted, implicit }
    }
}

fn paused_values() -> Values {
    Values {
        implicit: DeviceTarget::Allow,
        ..Values::DEFAULT
    }
}

fn bus(helper: Option<bool>) -> TestBus {
    let bus = TestBus::new(true, true);
    bus.bus().helper = helper;
    bus
}

fn set_paused(bus: &TestBus) {
    futures_executor::block_on(
        bus.fake
            .set_parameter(Parameter::ImplicitPolicyTarget(DeviceTarget::Allow)),
    )
    .unwrap();
}

fn ended(notices: &[Notice]) -> Option<(bool, Vec<DeviceHandle>)> {
    notices.iter().find_map(|n| match n {
        Notice::PausedEnded { late, let_in, .. } => Some((*late, let_in.clone())),
        _ => None,
    })
}

#[test]
fn choosing_paused_stores_the_deadline() {
    let dir = Dir::new("stores");
    let mut rig = Rig::start(&bus(Some(true)), &dir);
    rig.notices();
    rig.pause(5);
    assert_eq!(rig.values(), paused_values());
    assert_eq!(rig.keeper.borrow().deadline(), Some(START + 5 * 60));
    assert!(rig.notices().contains(&Notice::Deadline(Some(START + 300))));
    let stored = dir.stored().expect("the hold is on disk");
    assert_eq!(stored.paused_until, Some(START + 300));
    assert_eq!(values_of(&stored), Some(Values::DEFAULT));
}

#[test]
fn a_length_that_is_not_offered_gets_the_default() {
    let dir = Dir::new("default");
    let mut rig = Rig::start(&bus(Some(true)), &dir);
    rig.pause(7);
    assert_eq!(
        rig.keeper.borrow().deadline(),
        Some(START + PAUSE_DEFAULT * 60)
    );
}

#[test]
fn paused_ends_at_its_deadline_with_nobody_there() {
    let dir = Dir::new("ends");
    let mut rig = Rig::start(&bus(Some(true)), &dir);
    rig.pause(5);
    rig.notices();
    rig.wait(299);
    assert_eq!(rig.values(), paused_values());
    assert_eq!(rig.notices(), NONE);
    rig.wait(1);
    assert_eq!(rig.values(), Values::DEFAULT);
    let notices = rig.notices();
    assert_eq!(ended(&notices), Some((false, Vec::new())));
    assert!(notices.contains(&Notice::Deadline(None)));
    assert_eq!(dir.stored(), None);
}

#[test]
fn when_ending_fails_the_user_is_told_and_it_is_tried_again_later() {
    let dir = Dir::new("fails");
    // the helper refuses the caller: nobody is there to answer a password prompt
    let mut rig = Rig::start(&bus(Some(false)), &dir);
    rig.pause(5);
    rig.notices();
    rig.wait(300);
    assert_eq!(rig.values(), paused_values(), "Paused is still on");
    assert_eq!(
        rig.notices(),
        [Notice::EndFailed(Outcome::NoHelper)],
        "the tray gets an error to show, not Protected"
    );
    assert!(dir.stored().is_some(), "the hold stays");
    rig.wait(RETRY_SECONDS - 1);
    assert_eq!(rig.notices(), NONE, "no new attempt yet");
    rig.wait(1);
    assert_eq!(rig.notices(), [Notice::EndFailed(Outcome::NoHelper)]);
}

#[test]
fn without_the_helper_ending_fails_the_same_way() {
    let dir = Dir::new("nohelper");
    dir.store(&hold_for(Values::DEFAULT, Some(START - 1), false));
    let bus = bus(None);
    set_paused(&bus);
    let rig = Rig::start(&bus, &dir);
    assert_eq!(rig.notices(), [Notice::EndFailed(Outcome::NoHelper)]);
    assert_eq!(rig.values(), paused_values());
}

#[test]
fn a_paused_left_behind_past_its_deadline_ends_at_start_and_the_user_is_told() {
    let dir = Dir::new("left");
    dir.store(&hold_for(Values::DEFAULT, Some(START - 60), false));
    let bus = bus(Some(true));
    set_paused(&bus);
    let mut rig = Rig::start(&bus, &dir);
    assert_eq!(rig.values(), Values::DEFAULT);
    let notices = rig.notices();
    assert_eq!(ended(&notices), Some((true, Vec::new())));
    assert_eq!(dir.stored(), None);
    rig.wait(1);
    assert_eq!(rig.notices(), NONE);
}

#[test]
fn a_paused_found_without_a_deadline_ends_at_start_and_the_user_is_told() {
    let dir = Dir::new("missing");
    dir.store(&hold_for(Values::DEFAULT, None, false));
    let bus = bus(Some(true));
    set_paused(&bus);
    let rig = Rig::start(&bus, &dir);
    assert_eq!(rig.values(), Values::DEFAULT);
    assert_eq!(ended(&rig.notices()), Some((true, Vec::new())));
}

#[test]
fn an_allowing_state_found_at_start_with_no_hold_is_the_administrators_own() {
    let dir = Dir::new("no-hold");
    let bus = bus(Some(true));
    set_paused(&bus);
    let mut rig = Rig::start(&bus, &dir);
    assert_eq!(
        rig.values(),
        paused_values(),
        "there is nothing to go back to"
    );
    rig.wait(PAUSE_DEFAULT * 60 * 2);
    assert_eq!(rig.notices(), NONE);
}

#[test]
fn a_paused_still_inside_its_deadline_at_start_goes_on() {
    let dir = Dir::new("inside");
    dir.store(&hold_for(Values::DEFAULT, Some(START + 600), false));
    let bus = bus(Some(true));
    set_paused(&bus);
    let mut rig = Rig::start(&bus, &dir);
    assert_eq!(rig.values(), paused_values());
    assert_eq!(rig.keeper.borrow().deadline(), Some(START + 600));
    assert_eq!(rig.notices(), NONE);
    rig.wait(600);
    assert_eq!(rig.values(), Values::DEFAULT);
    assert_eq!(ended(&rig.notices()), Some((false, Vec::new())));
}

#[test]
fn a_paused_made_elsewhere_while_running_gets_the_default_length() {
    let dir = Dir::new("elsewhere");
    let bus = bus(Some(true));
    let mut rig = Rig::start(&bus, &dir);
    set_paused(&bus);
    rig.settle();
    assert_eq!(
        rig.keeper.borrow().deadline(),
        Some(START + PAUSE_DEFAULT * 60)
    );
    rig.wait(PAUSE_DEFAULT * 60);
    assert_eq!(rig.values(), Values::DEFAULT);
}

#[test]
fn devices_let_in_while_paused_are_listed_when_it_ends() {
    let dir = Dir::new("let-in");
    let mut rig = Rig::start(&bus(Some(true)), &dir);
    let before = rig
        .bus
        .fake
        .plug(PluggedDevice::new(0x1111, 0x0001, "Before"));
    rig.pause(5);
    rig.notices();
    let stick = rig
        .bus
        .fake
        .plug(PluggedDevice::new(0x2222, 0x0002, "Stick"));
    rig.settle();
    assert_eq!(rig.notices(), [Notice::LetIn(stick)]);
    rig.wait(300);
    let notices = rig.notices();
    assert_eq!(ended(&notices), Some((false, vec![stick])));
    assert!(!ended(&notices).unwrap().1.contains(&before));
    // and the stick stays allowed: ending Paused changes what happens to the next device only
    let devices = futures_executor::block_on(
        rig.bus
            .fake
            .list_devices(&crate::rule::Rule::new(crate::rule::Target::Match)),
    )
    .unwrap();
    assert!(
        devices
            .iter()
            .any(|d| d.handle == stick && d.target == DeviceTarget::Allow)
    );
}

#[test]
fn a_device_plugged_in_while_protected_is_not_let_in() {
    let dir = Dir::new("protected");
    let mut rig = Rig::start(&bus(Some(true)), &dir);
    rig.notices();
    let _stick = rig
        .bus
        .fake
        .plug(PluggedDevice::new(0x2222, 0x0002, "Stick"));
    rig.settle();
    assert_eq!(rig.notices(), NONE);
}

#[test]
fn ending_by_hand_forgets_the_hold_and_lists_what_came_in() {
    let dir = Dir::new("by-hand");
    let mut rig = Rig::start(&bus(Some(true)), &dir);
    rig.pause(60);
    let stick = rig
        .bus
        .fake
        .plug(PluggedDevice::new(0x2222, 0x0002, "Stick"));
    rig.settle();
    rig.notices();
    // quitting while Paused ends it first
    let now = rig.clock.get();
    rig.keeper.borrow_mut().end_now(now);
    rig.settle();
    assert_eq!(rig.values(), Values::DEFAULT);
    assert_eq!(ended(&rig.notices()), Some((false, vec![stick])));
    assert_eq!(dir.stored(), None);
}

#[test]
fn quitting_with_nobody_to_answer_ends_through_the_helper_and_never_loosens() {
    let bus = bus(Some(true));
    set_paused(&bus);
    let hold = hold_for(Values::DEFAULT, Some(START + 600), false);
    let helper = FakeHelper {
        fake: bus.fake.clone(),
        allowed: true,
    };
    futures_executor::block_on(end_with(&helper, &hold)).unwrap();
    let rig_values = futures_executor::block_on(
        bus.fake
            .get_parameter(crate::daemon::ParameterName::ImplicitPolicyTarget),
    )
    .unwrap();
    assert_eq!(
        rig_values,
        Parameter::ImplicitPolicyTarget(DeviceTarget::Block)
    );
    // a hold that names loose values, or none the app knows, changes nothing
    let mut loose = hold.clone();
    loose.implicit = "allow".to_owned();
    assert!(futures_executor::block_on(end_with(&helper, &loose)).is_err());
    let refused = FakeHelper {
        allowed: false,
        ..helper
    };
    assert_eq!(
        futures_executor::block_on(end_with(&refused, &hold)),
        Err(Error::NotAuthorized)
    );
}

#[test]
fn a_locked_baseline_is_kept_when_paused_ends() {
    let dir = Dir::new("locked-baseline");
    let bus = bus(Some(true));
    futures_executor::block_on(bus.fake.set_parameter(Parameter::InsertedDevicePolicy(
        InsertedDevicePolicy::Reject,
    )))
    .unwrap();
    let mut rig = Rig::start(&bus, &dir);
    rig.pause(5);
    rig.wait(300);
    assert_eq!(
        rig.values(),
        Values {
            inserted: InsertedDevicePolicy::Reject,
            implicit: DeviceTarget::Block
        }
    );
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

/// Paused for five minutes, with `plug` plugged in meanwhile, up to the moment it ends.
fn let_in_then_end(rig: &mut Rig, plug: PluggedDevice) -> DeviceHandle {
    rig.pause(5);
    let handle = rig.bus.fake.plug(plug);
    rig.settle();
    rig.wait(300);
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
fn devices_let_in_while_paused_are_blocked_after_the_grace_period() {
    let dir = Dir::new("grace");
    let mut rig = Rig::start(&bus(Some(true)), &dir);
    let stick = let_in_then_end(&mut rig, stick());
    let end = rig.clock.get();
    assert_eq!(
        block_at(&rig.notices()),
        Some(end + GRACE_SECONDS),
        "the user is told when"
    );
    rig.wait(GRACE_SECONDS - 1);
    assert_eq!(target(&rig, stick), Some(DeviceTarget::Allow));
    assert_eq!(rig.notices(), NONE);
    rig.wait(1);
    assert_eq!(target(&rig, stick), Some(DeviceTarget::Block));
    assert_eq!(
        rig.notices(),
        [Notice::LetInBlocked(vec![(stick, LetIn::Blocked)])]
    );
    rig.wait(GRACE_SECONDS);
    assert_eq!(rig.notices(), NONE, "once");
}

#[test]
fn a_device_allowed_always_in_the_grace_period_stays() {
    let dir = Dir::new("grace-always");
    let mut rig = Rig::start(&bus(Some(true)), &dir);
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
    let dir = Dir::new("grace-last");
    let mut rig = Rig::start(&bus(Some(true)), &dir);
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
    let dir = Dir::new("grace-keyboard");
    let bus = bus(Some(true));
    bus.bus().other_inputs = 1;
    let mut rig = Rig::start(&bus, &dir);
    let keyboard = let_in_then_end(&mut rig, PluggedDevice::new(0x3333, 0x0003, "Keyboard"));
    rig.wait(GRACE_SECONDS);
    assert_eq!(target(&rig, keyboard), Some(DeviceTarget::Block));
}

#[test]
fn paused_again_in_the_grace_period_blocks_nothing() {
    let dir = Dir::new("grace-again");
    let mut rig = Rig::start(&bus(Some(true)), &dir);
    let stick = let_in_then_end(&mut rig, stick());
    rig.pause(5);
    rig.notices();
    rig.wait(GRACE_SECONDS);
    assert_eq!(target(&rig, stick), Some(DeviceTarget::Allow));
    assert!(
        !rig.notices()
            .iter()
            .any(|n| matches!(n, Notice::LetInBlocked(_)))
    );
}

#[test]
fn without_the_helper_nothing_is_promised_or_blocked() {
    let dir = Dir::new("grace-nohelper");
    let mut rig = Rig::start(&bus(None), &dir);
    rig.pause(5);
    let stick = rig.bus.fake.plug(stick());
    rig.settle();
    rig.notices();
    // Paused ended some other way, with the daemon's own prompt
    futures_executor::block_on(
        rig.bus
            .fake
            .set_parameter(Parameter::ImplicitPolicyTarget(DeviceTarget::Block)),
    )
    .unwrap();
    rig.settle();
    assert_eq!(block_at(&rig.notices()), None);
    rig.wait(GRACE_SECONDS);
    assert_eq!(target(&rig, stick), Some(DeviceTarget::Allow));
    assert!(
        !rig.notices()
            .iter()
            .any(|n| matches!(n, Notice::LetInBlocked(_)))
    );
}

fn locked_values() -> Values {
    Values {
        inserted: InsertedDevicePolicy::Block,
        ..Values::DEFAULT
    }
}

#[test]
fn the_screen_lock_switches_to_locked_and_back_with_nobody_there() {
    let dir = Dir::new("screen");
    let mut rig = Rig::start(&bus(Some(true)), &dir);
    rig.screen(true, true);
    assert_eq!(rig.values(), locked_values());
    assert!(dir.stored().is_some_and(|h| h.screen_lock));
    rig.notices();
    let stick = rig.bus.fake.plug(stick());
    rig.settle();
    assert_eq!(target(&rig, stick), Some(DeviceTarget::Block));
    rig.screen(false, true);
    assert_eq!(rig.values(), Values::DEFAULT);
    assert!(rig.notices().contains(&Notice::Unlocked {
        blocked: vec![stick]
    }));
    assert_eq!(dir.stored(), None);
}

#[test]
fn the_screen_lock_changes_nothing_while_the_setting_is_off_or_without_the_helper() {
    let dir = Dir::new("screen-off");
    let mut rig = Rig::start(&bus(Some(true)), &dir);
    rig.screen(true, false);
    assert_eq!(rig.values(), Values::DEFAULT);
    let dir = Dir::new("screen-nohelper");
    let mut rig = Rig::start(&bus(None), &dir);
    rig.screen(true, true);
    assert_eq!(rig.values(), Values::DEFAULT);
    assert_eq!(dir.stored(), None);
}

#[test]
fn a_locked_chosen_by_hand_stays_after_unlock() {
    let dir = Dir::new("screen-by-hand");
    let bus = bus(Some(true));
    let mut rig = Rig::start(&bus, &dir);
    futures_executor::block_on(
        bus.fake
            .set_parameter(Parameter::InsertedDevicePolicy(InsertedDevicePolicy::Block)),
    )
    .unwrap();
    rig.settle();
    rig.screen(true, true);
    rig.screen(false, true);
    assert_eq!(rig.values(), locked_values());
    assert_eq!(dir.stored(), None);
}

#[test]
fn the_screen_lock_ends_paused_and_unlock_goes_back_to_protected() {
    let dir = Dir::new("screen-paused");
    let mut rig = Rig::start(&bus(Some(true)), &dir);
    rig.pause(60);
    let stick = rig.bus.fake.plug(stick());
    rig.settle();
    rig.notices();
    rig.screen(true, true);
    assert_eq!(rig.values(), locked_values());
    assert_eq!(ended(&rig.notices()), Some((false, vec![stick])));
    let hold = dir.stored().expect("the screen lock's hold");
    assert!(hold.screen_lock);
    assert_eq!(hold.paused_until, None);
    // the grace period runs out behind the lock screen
    rig.wait(GRACE_SECONDS);
    assert_eq!(target(&rig, stick), Some(DeviceTarget::Block));
    rig.screen(false, true);
    assert_eq!(rig.values(), Values::DEFAULT);
}

#[test]
fn a_failed_switch_is_told_and_tried_again() {
    let dir = Dir::new("screen-fails");
    let mut rig = Rig::start(&bus(Some(false)), &dir);
    rig.notices();
    rig.screen(true, true);
    assert_eq!(rig.values(), Values::DEFAULT);
    assert_eq!(
        rig.notices(),
        [Notice::ScreenFailed {
            locking: true,
            outcome: Outcome::NoHelper
        }]
    );
    rig.wait(RETRY_SECONDS - 1);
    assert_eq!(rig.notices(), NONE);
    rig.wait(1);
    assert_eq!(rig.notices().len(), 1, "tried again");
}

#[test]
fn a_lock_answered_busy_is_tried_again() {
    let dir = Dir::new("screen-lock-busy");
    let mut rig = Rig::start(&bus(Some(true)), &dir);
    let stick = rig.bus.fake.plug(stick());
    rig.settle();
    rig.occupy(stick);
    rig.screen(true, true);
    assert_eq!(rig.values(), Values::DEFAULT, "busy: nothing changed yet");
    assert_eq!(rig.keeper.borrow().retry_at(), Some(START + 2));
    rig.wait(2);
    assert_eq!(rig.values(), locked_values());
    assert!(dir.stored().is_some_and(|h| h.screen_lock));
    assert_eq!(rig.keeper.borrow().retry_at(), None);
}

#[test]
fn an_unlock_answered_busy_is_tried_again() {
    let dir = Dir::new("screen-unlock-busy");
    let mut rig = Rig::start(&bus(Some(true)), &dir);
    let stick = rig.bus.fake.plug(stick());
    rig.settle();
    rig.screen(true, true);
    assert_eq!(rig.values(), locked_values());
    rig.notices();
    rig.occupy(stick);
    rig.screen(false, true);
    assert_eq!(rig.values(), locked_values(), "busy: nothing changed yet");
    rig.wait(2);
    assert_eq!(rig.values(), Values::DEFAULT);
    assert!(
        rig.notices()
            .iter()
            .any(|n| matches!(n, Notice::Unlocked { .. }))
    );
    assert_eq!(dir.stored(), None);
}

#[test]
fn an_unlock_that_fails_is_told_and_tried_again() {
    let dir = Dir::new("screen-unlock-fails");
    let mut rig = Rig::start(&bus(Some(true)), &dir);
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
    assert_eq!(dir.stored(), None);
}

#[test]
fn an_unlock_while_the_lock_is_asked_goes_back_when_the_reply_comes_first() {
    // the fake daemon answers before its signal arrives
    let dir = Dir::new("screen-unlock-in-flight");
    let mut rig = Rig::start(&bus(Some(true)), &dir);
    rig.screen_unsettled(true, true);
    rig.screen_unsettled(false, true);
    rig.settle();
    assert_eq!(rig.values(), Values::DEFAULT);
    assert_eq!(dir.stored(), None);
}

#[test]
fn an_unlock_while_the_lock_is_asked_goes_back_when_the_signal_comes_first() {
    let dir = Dir::new("screen-unlock-signal-first");
    let (commands, mut receiver) = unbounded();
    let mut keeper = Keeper::new(File::open(Some(dir.file())), commands);
    let reported = |now| Update::Protection {
        now,
        baseline: Values::DEFAULT,
        helper: true,
    };
    let mut asked = || {
        std::iter::from_fn(|| receiver.try_recv().ok())
            .filter_map(|command| match command {
                Command::Protect(request) => Some(request),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    keeper.hear(&reported(Values::DEFAULT), START);
    keeper.screen(true, true, START);
    let [lock] = asked().try_into().expect("Locked is asked for");
    assert_eq!(lock.ticket, LOCK_TICKET);
    keeper.screen(false, true, START);
    keeper.hear(&reported(locked_values()), START);
    keeper.hear(
        &Update::Protected {
            request: lock,
            outcome: Outcome::Done,
        },
        START,
    );
    let [unlock] = asked().try_into().expect("back to Protected at once");
    assert_eq!(unlock.ticket, UNLOCK_TICKET);
    keeper.hear(&reported(Values::DEFAULT), START);
    keeper.hear(
        &Update::Protected {
            request: unlock,
            outcome: Outcome::Done,
        },
        START,
    );
    assert_eq!(keeper.hold(), None);
    assert_eq!(dir.stored(), None);
}

#[test]
fn ending_by_hand_while_busy_is_tried_again() {
    let dir = Dir::new("end-busy");
    let mut rig = Rig::start(&bus(Some(true)), &dir);
    let stick = rig.bus.fake.plug(stick());
    rig.settle();
    rig.pause(60);
    rig.occupy(stick);
    let now = rig.clock.get();
    rig.keeper.borrow_mut().end_now(now);
    rig.settle();
    assert_eq!(rig.values(), paused_values(), "busy: still Paused");
    rig.wait(2);
    assert_eq!(rig.values(), Values::DEFAULT);
    assert_eq!(dir.stored(), None);
}

#[test]
fn a_screen_lock_left_behind_ends_at_start_when_the_screen_is_unlocked() {
    let dir = Dir::new("screen-left");
    dir.store(&hold_for(Values::DEFAULT, None, true));
    let bus = bus(Some(true));
    futures_executor::block_on(
        bus.fake
            .set_parameter(Parameter::InsertedDevicePolicy(InsertedDevicePolicy::Block)),
    )
    .unwrap();
    let mut rig = Rig::start(&bus, &dir);
    rig.screen(false, true);
    assert_eq!(rig.values(), Values::DEFAULT);
    assert_eq!(dir.stored(), None);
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
    let dir = Dir::new("bridge-paused");
    let mut rig = Rig::start(&bus(Some(true)), &dir);
    rig.pause(5);
    new_bridge(&mut rig);
    assert_eq!(rig.values(), paused_values());
    assert_eq!(rig.keeper.borrow().deadline(), Some(START + 300));
    assert!(rig.keeper.borrow().paused(), "still read as Paused");
    rig.notices();
    rig.wait(300);
    assert_eq!(rig.values(), Values::DEFAULT);
    assert_eq!(ended(&rig.notices()), Some((false, Vec::new())));
    assert_eq!(dir.stored(), None);
}

#[test]
fn a_new_bridge_keeps_the_screen_lock_hold() {
    let dir = Dir::new("bridge-screen");
    let mut rig = Rig::start(&bus(Some(true)), &dir);
    rig.screen(true, true);
    assert_eq!(rig.values(), locked_values());
    new_bridge(&mut rig);
    assert!(dir.stored().is_some_and(|h| h.screen_lock));
    rig.screen(false, true);
    assert_eq!(rig.values(), Values::DEFAULT);
    assert_eq!(dir.stored(), None);
}

#[test]
fn a_daemon_back_to_its_configuration_forgets_the_hold() {
    let dir = Dir::new("daemon-restart");
    let mut rig = Rig::start(&bus(Some(true)), &dir);
    rig.pause(5);
    rig.bus.stop();
    rig.bus.fake.start();
    futures_executor::block_on(
        rig.bus
            .fake
            .set_parameter(Parameter::ImplicitPolicyTarget(DeviceTarget::Block)),
    )
    .unwrap();
    rig.bus.start();
    rig.settle();
    assert_eq!(dir.stored(), None);
    assert_eq!(rig.keeper.borrow().deadline(), None);
    rig.notices();
    rig.wait(300);
    assert_eq!(rig.notices(), NONE);
    assert_eq!(rig.values(), Values::DEFAULT);
}

#[test]
fn the_screen_lock_ends_paused_with_the_helper_even_with_the_setting_off() {
    let dir = Dir::new("screen-ends-paused");
    let mut rig = Rig::start(&bus(Some(true)), &dir);
    rig.pause(60);
    rig.notices();
    rig.screen(true, false);
    assert_eq!(rig.values(), Values::DEFAULT, "Protected, not Locked");
    assert_eq!(ended(&rig.notices()), Some((false, Vec::new())));
    assert_eq!(dir.stored(), None);
    rig.screen(false, false);
    assert_eq!(rig.values(), Values::DEFAULT);
}

#[test]
fn without_the_helper_the_screen_lock_leaves_paused_alone() {
    let dir = Dir::new("screen-paused-nohelper");
    let bus = bus(None);
    let mut rig = Rig::start(&bus, &dir);
    set_paused(&bus);
    rig.settle();
    rig.notices();
    rig.screen(true, false);
    rig.screen(true, true);
    assert_eq!(rig.values(), paused_values());
    assert_eq!(rig.notices(), NONE);
    assert!(dir.stored().is_some(), "the hold stays");
}

#[test]
fn paused_is_refused_before_any_prompt_while_the_hold_cannot_be_stored() {
    let dir = Dir::new("refused");
    fs::write(dir.file(), "version = 99\n").unwrap();
    let (commands, mut receiver) = unbounded();
    let mut keeper = Keeper::new(File::open(Some(dir.file())), commands.clone());
    assert_eq!(keeper.pause(1, 5), Err(crate::store::Problem::Newer(99)));
    let mut homeless = Keeper::new(File::open(None), commands);
    assert!(matches!(
        homeless.pause(2, 5),
        Err(crate::store::Problem::Unwritable(_))
    ));
    assert!(receiver.try_recv().is_err(), "nothing was sent to the loop");
}

#[test]
fn a_clock_set_back_leaves_no_more_than_the_longest_paused() {
    let dir = Dir::new("clock-back");
    let mut rig = Rig::start(&bus(Some(true)), &dir);
    rig.pause(60);
    let back = START - 60 * 60;
    rig.clock.set(back);
    rig.wait(0);
    let longest = back + crate::protection::PAUSE_LONGEST * 60;
    assert_eq!(rig.keeper.borrow().deadline(), Some(longest));
    assert_eq!(dir.stored().and_then(|h| h.paused_until), Some(longest));
}
