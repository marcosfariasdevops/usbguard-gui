//! The connection loop against a [`FakeDaemon`] behind a bus that can lose the daemon, the service
//! and itself.

use std::cell::RefCell;
use std::future::{Future, pending, ready};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_channel::mpsc::{UnboundedSender, unbounded};
use futures_executor::LocalPool;
use futures_util::task::LocalSpawnExt;

use super::*;
use crate::daemon::{DeviceHandle, FakeDaemon, InsertedDevicePolicy, PluggedDevice};

#[derive(PartialEq)]
enum Fault {
    None,
    /// There is no system bus to connect to.
    BusDown,
    /// Asking the bus whether the service runs never gets an answer.
    Hangs,
}

pub(crate) struct Bus {
    installed: bool,
    running: bool,
    fault: Fault,
    incompatible: Option<String>,
    pub(crate) other_inputs: usize,
    /// The helper of ADR 0007: `None` when it is not installed, else whether polkit allows the caller.
    pub(crate) helper: Option<bool>,
    /// Every wait the loop asked for. None takes any time, unless `sleep_parks`.
    pub(crate) slept: Vec<Duration>,
    /// A wait lasts until [`TestBus::wake`], or until something else wakes the loop.
    pub(crate) sleep_parks: bool,
    sleepers: Vec<futures_channel::oneshot::Sender<()>>,
    subscribers: Vec<UnboundedSender<Event>>,
}

/// A system bus with one `org.usbguard1` that comes and goes.
#[derive(Clone)]
pub(crate) struct TestBus {
    pub(crate) fake: FakeDaemon,
    bus: Arc<Mutex<Bus>>,
    /// What the Helper keeps; it can keep a deadline.
    pub(crate) held: Arc<Mutex<Held>>,
}

impl TestBus {
    pub(crate) fn new(installed: bool, running: bool) -> Self {
        let fake = FakeDaemon::new();
        if !running {
            fake.stop();
        }
        Self {
            fake,
            bus: Arc::new(Mutex::new(Bus {
                installed,
                running,
                fault: Fault::None,
                incompatible: None,
                other_inputs: 0,
                helper: None,
                slept: Vec::new(),
                sleep_parks: false,
                sleepers: Vec::new(),
                subscribers: Vec::new(),
            })),
            held: Arc::new(Mutex::new(Held {
                state: crate::protect::HelperState {
                    can_pause: true,
                    ..crate::protect::HelperState::default()
                },
                now: 0,
            })),
        }
    }

    /// The Helper as root sees it, as its timer reaches it.
    pub(crate) fn root_helper(&self) -> FakeHelper {
        FakeHelper {
            fake: self.fake.clone(),
            allowed: true,
            held: Arc::clone(&self.held),
        }
    }

    pub(crate) fn bus(&self) -> std::sync::MutexGuard<'_, Bus> {
        self.bus.lock().unwrap()
    }

    fn announce(&self, event: &Event) {
        for subscriber in &self.bus().subscribers {
            subscriber.unbounded_send(event.clone()).unwrap();
        }
    }

    pub(crate) fn stop(&self) {
        self.fake.stop();
        self.bus().running = false;
        self.announce(&Event::DaemonStopped);
    }

    /// Ends the waits of [`Bus::sleep_parks`].
    pub(crate) fn wake(&self) {
        for sleeper in self.bus().sleepers.drain(..) {
            let _ = sleeper.send(());
        }
    }

    pub(crate) fn start(&self) {
        self.fake.start();
        let mut bus = self.bus();
        bus.installed = true;
        bus.running = true;
        drop(bus);
        self.announce(&Event::DaemonStarted);
    }
}

/// What the fake Helper keeps (ADR 0025), and the time it goes by.
#[derive(Clone, Debug, Default)]
pub(crate) struct Held {
    pub(crate) state: crate::protect::HelperState,
    pub(crate) now: u64,
}

impl Held {
    /// A running Paused is over: the hold notes when, as the Helper's does.
    fn ended(&mut self) {
        let now = self.now;
        if let Some(hold) = self.state.hold.as_mut().filter(|h| h.paused()) {
            hold.paused_until = None;
            hold.ended = Some(now);
            hold.end_failed = false;
        }
    }

    /// Forgets an ended hold, as `Settle` does.
    pub(crate) fn settle(&mut self) {
        if let Some(hold) = self.state.hold.as_mut()
            && hold.ended.is_some()
        {
            hold.ended = None;
            hold.present.clear();
            hold.end_failed = false;
        }
        self.drop_empty();
    }

    /// A hold that holds nothing any more goes.
    fn drop_empty(&mut self) {
        if self
            .state
            .hold
            .as_ref()
            .is_some_and(|h| !h.paused() && !h.screen_lock && h.ended.is_none())
        {
            self.state.hold = None;
        }
    }
}

/// The helper, in front of the fake daemon: it sets only protective values, as ADR 0007 says, and
/// keeps the hold as ADR 0025 says.
pub(crate) struct FakeHelper {
    pub(crate) fake: FakeDaemon,
    pub(crate) allowed: bool,
    pub(crate) held: Arc<Mutex<Held>>,
}

impl FakeHelper {
    fn held(&self) -> std::sync::MutexGuard<'_, Held> {
        self.held.lock().unwrap()
    }

    /// Ends a running Paused as the Helper does: back to the baseline, the hold ended.
    pub(crate) async fn end(&self) -> Result<(), Error> {
        let hold = self.held().state.hold.clone();
        let Some(hold) = hold.filter(Hold::paused) else {
            return Ok(());
        };
        let baseline = values_of(&hold).expect("a hold the fake made");
        self.fake
            .set_parameter(Parameter::ImplicitPolicyTarget(baseline.implicit))
            .await?;
        self.held().ended();
        Ok(())
    }

    fn check(&self) -> Result<(), Error> {
        if self.allowed {
            Ok(())
        } else {
            Err(Error::NotAuthorized)
        }
    }
}

impl crate::protect::Tightener for FakeHelper {
    async fn set(&self, change: Parameter) -> Result<Parameter, Error> {
        self.check()?;
        let Parameter::ImplicitPolicyTarget(implicit) = self
            .fake
            .get_parameter(ParameterName::ImplicitPolicyTarget)
            .await?
        else {
            unreachable!("asked for ImplicitPolicyTarget");
        };
        if !crate::protect::protective(change, implicit) {
            return Err(Error::Refused("would loosen protection".to_owned()));
        }
        let old = self.fake.set_parameter(change).await?;
        if matches!(change, Parameter::ImplicitPolicyTarget(_)) {
            self.held().ended();
        }
        Ok(old)
    }

    async fn block(&self, device: crate::daemon::DeviceHandle) -> Result<(), Error> {
        self.check()?;
        let rules: Vec<crate::rule::Rule> = self
            .fake
            .list_rules(None)
            .await?
            .into_iter()
            .map(|r| r.rule)
            .collect();
        let Parameter::ImplicitPolicyTarget(implicit) = self
            .fake
            .get_parameter(ParameterName::ImplicitPolicyTarget)
            .await?
        else {
            unreachable!("asked for ImplicitPolicyTarget");
        };
        let found = self
            .fake
            .list_devices(&crate::rule::Rule::new(crate::rule::Target::Match))
            .await?
            .into_iter()
            .find(|d| d.handle == device)
            .ok_or_else(|| Error::Refused("gone".to_owned()))?;
        if !crate::protect::blockable(&found, &rules, implicit) {
            return Err(Error::Refused("the policy may let it in".to_owned()));
        }
        self.fake
            .apply_device_policy(device, crate::daemon::DeviceTarget::Block, false)
            .await
            .map(|_| ())
    }

    async fn pause(&self, minutes: u64) -> Result<u64, Error> {
        if !crate::protection::PAUSE_CHOICES.contains(&minutes) {
            return Err(Error::Refused("not a length on offer".to_owned()));
        }
        if !self.held().state.can_pause {
            return Err(Error::Refused("no timer".to_owned()));
        }
        self.check()?;
        let values = read_values(&self.fake).await?;
        let (running, until) = {
            let held = self.held();
            (held.state.hold.clone(), held.now + minutes * 60)
        };
        if values.implicit == DeviceTarget::Allow && !running.as_ref().is_some_and(Hold::paused) {
            return Err(Error::Refused(
                "the baseline lets them in already".to_owned(),
            ));
        }
        let mut hold = running.unwrap_or_else(|| crate::protection::hold_for(values, None, false));
        if !hold.paused() && hold.ended.is_none() {
            hold.present = self
                .fake
                .list_devices(&crate::rule::Rule::new(crate::rule::Target::Match))
                .await?
                .iter()
                .map(|d| d.handle.0)
                .collect();
        }
        hold.paused_until = Some(until);
        hold.ended = None;
        hold.end_failed = false;
        self.held().state.hold = Some(hold);
        self.fake
            .set_parameter(Parameter::ImplicitPolicyTarget(DeviceTarget::Allow))
            .await?;
        Ok(until)
    }

    async fn end_paused(&self) -> Result<(), Error> {
        self.check()?;
        self.end().await
    }

    async fn lock_for_screen(&self) -> Result<(), Error> {
        self.check()?;
        self.end().await?;
        let values = read_values(&self.fake).await?;
        let by_screen = self
            .held()
            .state
            .hold
            .as_ref()
            .is_some_and(|h| h.screen_lock);
        if values.inserted == InsertedDevicePolicy::Block && !by_screen {
            // a Locked the user chose
            return Ok(());
        }
        self.fake
            .set_parameter(Parameter::InsertedDevicePolicy(InsertedDevicePolicy::Block))
            .await?;
        let mut kept = self.held();
        match kept.state.hold.as_mut() {
            Some(hold) => hold.screen_lock = true,
            None => kept.state.hold = Some(crate::protection::hold_for(values, None, true)),
        }
        Ok(())
    }

    async fn unlock_for_screen(&self) -> Result<(), Error> {
        self.check()?;
        let hold = self.held().state.hold.clone();
        let Some(hold) = hold.filter(|h| h.screen_lock) else {
            return Ok(());
        };
        let baseline = values_of(&hold).expect("a hold the fake made");
        self.fake
            .set_parameter(Parameter::InsertedDevicePolicy(baseline.inserted))
            .await?;
        let mut kept = self.held();
        if let Some(screen) = kept.state.hold.as_mut() {
            screen.screen_lock = false;
        }
        kept.drop_empty();
        Ok(())
    }
}

impl Connector for TestBus {
    type Daemon = FakeDaemon;
    type Helper = FakeHelper;

    fn helper(&self) -> impl Future<Output = Option<FakeHelper>> {
        ready(self.bus().helper.map(|allowed| FakeHelper {
            fake: self.fake.clone(),
            allowed,
            held: Arc::clone(&self.held),
        }))
    }

    async fn availability(&self) -> Result<Availability, Error> {
        if self.bus().fault == Fault::Hangs {
            pending::<()>().await;
        }
        let bus = self.bus();
        Ok(if bus.running {
            Availability::Running
        } else if bus.installed {
            Availability::Stopped
        } else {
            Availability::NotInstalled
        })
    }

    fn other_inputs(&self) -> usize {
        self.bus().other_inputs
    }

    fn sleep(&self, time: Duration) -> impl Future<Output = ()> + Send {
        let mut bus = self.bus();
        bus.slept.push(time);
        let parked = bus.sleep_parks.then(|| {
            let (wake, parked) = futures_channel::oneshot::channel();
            bus.sleepers.push(wake);
            parked
        });
        async move {
            if let Some(parked) = parked {
                let _ = parked.await;
            }
        }
    }

    fn connect(&self) -> impl Future<Output = Result<FakeDaemon, Error>> {
        let bus = self.bus();
        ready(if !bus.running {
            Err(Error::NotRunning)
        } else if let Some(why) = &bus.incompatible {
            Err(Error::Incompatible(why.clone()))
        } else {
            Ok(self.fake.clone())
        })
    }

    fn owner_events(&self) -> impl Future<Output = Result<Events, Error>> {
        let mut bus = self.bus();
        if bus.fault == Fault::BusDown {
            return ready(Err(Error::Other("no system bus".to_owned())));
        }
        let (tx, rx) = unbounded();
        bus.subscribers.push(tx);
        ready(Ok(Box::pin(rx)))
    }
}

struct Harness {
    pool: LocalPool,
    bus: TestBus,
    commands: UnboundedSender<Command>,
    states: Rc<RefCell<Vec<State>>>,
}

impl Harness {
    fn new(bus: &TestBus) -> Self {
        let mut pool = LocalPool::new();
        let (commands, receiver) = unbounded();
        let states = Rc::new(RefCell::new(Vec::new()));
        let (seen, owned) = (Rc::clone(&states), bus.clone());
        pool.spawner()
            .spawn_local(async move {
                run(&owned, receiver, |state| seen.borrow_mut().push(state)).await;
            })
            .unwrap();
        pool.run_until_stalled();
        Self {
            pool,
            bus: bus.clone(),
            commands,
            states,
        }
    }

    /// Lets the loop settle, then returns the states entered since the last call.
    fn states(&mut self) -> Vec<State> {
        self.pool.run_until_stalled();
        std::mem::take(&mut *self.states.borrow_mut())
    }

    fn retry(&self) {
        self.commands.unbounded_send(Command::Retry).unwrap();
    }
}

fn devices(state: &State) -> &[Device] {
    match state {
        State::Connected { devices } => devices,
        other => panic!("not connected: {other:?}"),
    }
}

fn keyboard(bus: &TestBus) -> DeviceHandle {
    bus.fake
        .plug(PluggedDevice::new(0x046d, 0xc31c, "Keyboard"))
}

#[test]
fn every_state_has_a_distinct_key() {
    let states = [
        State::Connecting,
        State::Connected { devices: vec![] },
        State::NotRunning,
        State::NotInstalled,
        State::Incompatible("why".to_owned()),
        State::ReadsDenied,
        State::Error("why".to_owned()),
    ];
    let mut keys: Vec<_> = states.iter().map(State::key).collect();
    keys.sort_unstable();
    keys.dedup();
    assert_eq!(keys.len(), states.len());
    assert_eq!(states[4].detail(), "why");
    assert_eq!(states[5].key(), "readsDenied");
    assert_eq!(states[2].detail(), "");
}

#[test]
fn connects_and_lists_the_devices() {
    let bus = TestBus::new(true, true);
    let handle = keyboard(&bus);
    let mut h = Harness::new(&bus);
    let states = h.states();
    assert_eq!(states.len(), 2);
    assert_eq!(states[0], State::Connecting);
    assert_eq!(devices(&states[1])[0].handle, handle);
}

#[test]
fn a_service_that_is_not_installed_is_reported_and_found_when_it_starts() {
    let bus = TestBus::new(false, false);
    let mut h = Harness::new(&bus);
    assert_eq!(h.states(), [State::Connecting, State::NotInstalled]);
    h.bus.start();
    let states = h.states();
    assert_eq!(states[0], State::Connecting);
    assert!(matches!(states[1], State::Connected { .. }));
}

#[test]
fn a_stopped_service_is_not_connected_to_and_is_found_when_it_starts() {
    let bus = TestBus::new(true, false);
    let mut h = Harness::new(&bus);
    assert_eq!(h.states(), [State::Connecting, State::NotRunning]);
    h.bus.start();
    assert!(matches!(h.states()[1], State::Connected { .. }));
}

#[test]
fn losing_the_daemon_and_getting_it_back_lists_the_devices_again() {
    let bus = TestBus::new(true, true);
    let old = keyboard(&bus);
    let mut h = Harness::new(&bus);
    assert_eq!(devices(&h.states()[1])[0].handle, old);

    h.bus.stop();
    assert_eq!(h.states(), [State::NotRunning]);

    h.bus.start();
    let states = h.states();
    assert_eq!(states[0], State::Connecting);
    let listed = devices(&states[1]);
    assert_eq!(listed.len(), 1);
    assert_ne!(listed[0].handle, old, "the old handle is dropped");
}

#[test]
fn an_incompatible_service_is_reported_until_retry_finds_it_fixed() {
    let bus = TestBus::new(true, true);
    bus.bus().incompatible = Some("no listDevices".to_owned());
    let mut h = Harness::new(&bus);
    assert_eq!(
        h.states(),
        [
            State::Connecting,
            State::Incompatible("no listDevices".to_owned())
        ]
    );
    h.bus.bus().incompatible = None;
    h.retry();
    assert!(matches!(h.states()[1], State::Connected { .. }));
}

#[test]
fn a_missing_system_bus_is_an_error_that_retry_recovers_from() {
    let bus = TestBus::new(true, true);
    bus.bus().fault = Fault::BusDown;
    let mut h = Harness::new(&bus);
    assert_eq!(h.states(), [State::Error("no system bus".to_owned())]);
    h.bus.bus().fault = Fault::None;
    h.retry();
    let states = h.states();
    assert!(matches!(states.last(), Some(State::Connected { .. })));
}

#[test]
fn a_call_that_never_answers_leaves_the_loop_free_to_react() {
    let bus = TestBus::new(true, true);
    bus.bus().fault = Fault::Hangs;
    let mut h = Harness::new(&bus);
    assert_eq!(h.states(), [State::Connecting]);

    h.bus.stop();
    assert_eq!(h.states(), [State::NotRunning]);

    h.bus.bus().fault = Fault::None;
    h.bus.start();
    assert!(matches!(h.states()[1], State::Connected { .. }));
}

#[test]
fn denied_reads_are_their_own_state_not_a_crash() {
    use crate::daemon::{Call, Failure};
    for call in [Call::ListDevices, Call::ListRules] {
        let bus = TestBus::new(true, true);
        bus.fake.fail_next(call, Failure::PolkitDenied);
        let mut h = Harness::new(&bus);
        assert_eq!(h.states(), [State::Connecting, State::ReadsDenied]);
        // the user fixes polkit and tries again
        h.retry();
        assert!(matches!(h.states()[1], State::Connected { .. }));
    }
}

// #128: what the daemon lists and this app cannot read is shown as such, not a reason to stop
#[test]
fn a_rule_and_a_device_that_cannot_be_read_do_not_stop_the_app() {
    let bus = TestBus::new(true, true);
    let fake = bus.fake.clone().with_unparsed_rule("allow frobnicate 3");
    let bus = TestBus { fake, ..bus };
    let keyboard = keyboard(&bus);
    let odd = bus.fake.plug_described("id 1234:5679 frobnicate 3");

    let (commands, receiver) = unbounded::<Command>();
    let mut updates = Vec::new();
    let mut pool = LocalPool::new();
    pool.run_until(async {
        let run = run_with(&bus, receiver, |update| updates.push(update));
        drop(commands);
        run.await;
    });
    let connected = updates
        .iter()
        .find_map(|u| match u {
            Update::State(State::Connected { devices }) => Some(devices.clone()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("not connected: {updates:?}"));
    let handles: Vec<DeviceHandle> = connected.iter().map(|d| d.handle).collect();
    assert_eq!(handles, [keyboard, odd]);
    assert!(connected[1].unreadable.is_some());
    assert!(
        updates.contains(&Update::Policy { empty: false }),
        "a rule that cannot be read is still a rule"
    );
}

// #114: usbguard-dbus takes its name about a second before it reaches the daemon, and says
// nothing when it does
#[test]
fn a_bridge_that_is_not_ready_yet_is_asked_again_until_it_is() {
    let bus = TestBus::new(true, true);
    let mut h = Harness::new(&bus);
    assert!(matches!(h.states()[1], State::Connected { .. }));
    assert_eq!(h.bus.bus().slept, []);

    h.bus.stop();
    assert_eq!(h.states(), [State::NotRunning]);
    h.bus.fake.not_ready_for(3);
    h.bus.start();
    let states = h.states();
    assert_eq!(states.len(), 2, "{states:?}");
    assert_eq!(states[0], State::Connecting);
    assert!(matches!(states[1], State::Connected { .. }));
    assert_eq!(
        h.bus.bus().slept,
        [RETRY_FIRST, RETRY_FIRST * 2, RETRY_FIRST * 4],
        "each wait twice the one before"
    );
}

#[test]
fn a_bridge_that_never_gets_ready_is_not_running_after_the_bound_and_retry_still_works() {
    let bus = TestBus::new(true, true);
    bus.fake.set_bridge_connected(false);
    let mut h = Harness::new(&bus);
    assert_eq!(h.states(), [State::Connecting, State::NotRunning]);
    let slept = std::mem::take(&mut h.bus.bus().slept);
    let total: Duration = slept.iter().sum();
    assert!(
        total >= RETRY_FOR && total < RETRY_FOR + RETRY_LONGEST,
        "{total:?}"
    );
    assert!(slept.iter().all(|wait| *wait <= RETRY_LONGEST));
    assert!(slept.is_sorted());

    h.bus.fake.set_bridge_connected(true);
    h.retry();
    let states = h.states();
    assert_eq!(states[0], State::Connecting);
    assert!(matches!(states[1], State::Connected { .. }));
    assert_eq!(h.bus.bus().slept, []);
}

#[test]
fn a_stopped_service_is_not_running_at_once() {
    let bus = TestBus::new(true, false);
    let mut h = Harness::new(&bus);
    assert_eq!(h.states(), [State::Connecting, State::NotRunning]);
    assert_eq!(
        h.bus.bus().slept,
        [],
        "nothing to wait for: the name has no owner"
    );
}

#[test]
fn the_wait_for_a_bridge_gives_way_to_a_trigger() {
    let bus = TestBus::new(true, true);
    bus.bus().sleep_parks = true;
    bus.fake.set_bridge_connected(false);
    let mut h = Harness::new(&bus);
    assert_eq!(h.states(), [State::Connecting], "waiting");

    h.bus.stop();
    assert_eq!(h.states(), [State::NotRunning]);
    h.bus.fake.set_bridge_connected(true);
    h.bus.start();
    assert!(matches!(h.states()[1], State::Connected { .. }));
}

// only usbguard-dbus restarted: the daemon kept the values the hold made, so the hold stays
#[test]
fn a_bridge_restart_that_is_slow_to_get_ready_keeps_the_holds_baseline() {
    use crate::daemon::DeviceTarget;
    use crate::protection::{Protection, Values, hold_for};

    let bus = TestBus::new(true, true);
    futures_executor::block_on(
        bus.fake
            .set_parameter(Parameter::ImplicitPolicyTarget(DeviceTarget::Allow)),
    )
    .unwrap();
    let mut pool = LocalPool::new();
    let (_commands, receiver) = unbounded::<Command>();
    let seen = Rc::new(RefCell::new(Vec::new()));
    let (heard, owned) = (Rc::clone(&seen), bus.clone());
    pool.spawner()
        .spawn_local(async move {
            let hold = hold_for(Values::DEFAULT, None, false);
            run_from(&owned, receiver, Some(hold), |u| heard.borrow_mut().push(u)).await;
        })
        .unwrap();
    pool.run_until_stalled();
    seen.borrow_mut().clear();

    bus.stop();
    bus.fake.not_ready_for(2);
    bus.start();
    pool.run_until_stalled();
    let updates = seen.borrow();
    let states: Vec<&'static str> = updates
        .iter()
        .filter_map(|u| match u {
            Update::State(state) => Some(state.key()),
            _ => None,
        })
        .collect();
    assert_eq!(states, ["notRunning", "connecting", "connected"]);
    let protection: Vec<(Protection, Values)> = updates
        .iter()
        .filter_map(|u| match u {
            Update::Protection { now, baseline, .. } => {
                Some((Protection::of(*now, *baseline), *baseline))
            }
            _ => None,
        })
        .collect();
    assert_eq!(protection, [(Protection::Paused, Values::DEFAULT)]);
}

/// The loop with everything it reports, for the tests of what the bus does not announce.
struct Loop {
    pool: LocalPool,
    bus: TestBus,
    commands: UnboundedSender<Command>,
    updates: Rc<RefCell<Vec<Update>>>,
}

impl Loop {
    /// Connected, with the updates of connecting read.
    fn new(bus: &TestBus, hold: Option<Hold>) -> Self {
        let mut pool = LocalPool::new();
        let (commands, receiver) = unbounded();
        let updates = Rc::new(RefCell::new(Vec::new()));
        let (seen, owned) = (Rc::clone(&updates), bus.clone());
        pool.spawner()
            .spawn_local(async move {
                run_from(&owned, receiver, hold, |u| seen.borrow_mut().push(u)).await;
            })
            .unwrap();
        pool.run_until_stalled();
        updates.borrow_mut().clear();
        Self {
            pool,
            bus: bus.clone(),
            commands,
            updates,
        }
    }

    fn updates(&mut self) -> Vec<Update> {
        self.pool.run_until_stalled();
        std::mem::take(&mut *self.updates.borrow_mut())
    }

    fn send(&self, command: Command) {
        self.commands.unbounded_send(command).unwrap();
    }

    fn allow(&self, ticket: u64, device: DeviceHandle) {
        self.send(Command::Act(crate::devices::Request {
            ticket,
            device,
            action: crate::devices::Action::Allow,
            confirmed: false,
        }));
    }
}

/// The states among `updates`, by key.
fn keys(updates: &[Update]) -> Vec<&'static str> {
    updates
        .iter()
        .filter_map(|u| match u {
            Update::State(state) => Some(state.key()),
            _ => None,
        })
        .collect()
}

/// The outcome of each device request among `updates`, by key.
fn finished(updates: &[Update]) -> Vec<&'static str> {
    updates
        .iter()
        .filter_map(|u| match u {
            Update::Finished { outcome, .. } => Some(outcome.key()),
            _ => None,
        })
        .collect()
}

// #118: Retry is also how the pages read everything again while connected
mod retry_during_a_request {
    use super::*;
    use crate::daemon::{Call, DeviceTarget};

    fn target(bus: &TestBus, device: DeviceHandle) -> DeviceTarget {
        let query = crate::rule::Rule::new(crate::rule::Target::Match);
        futures_executor::block_on(bus.fake.list_devices(&query))
            .unwrap()
            .into_iter()
            .find(|d| d.handle == device)
            .expect("connected")
            .target
    }

    #[test]
    fn retry_waits_for_the_request_and_reports_its_real_outcome_first() {
        let bus = TestBus::new(true, true);
        let device = keyboard(&bus);
        let mut watch = Loop::new(&bus, None);
        // the request waits at its password prompt
        watch.bus.fake.hold_next(Call::ApplyDevicePolicy);
        watch.allow(1, device);
        watch.send(Command::Retry);
        let waiting = watch.updates();
        assert_eq!(finished(&waiting), [] as [&str; 0], "{waiting:?}");
        assert_eq!(keys(&waiting), [] as [&str; 0], "the session stays");

        // the user answers the prompt
        watch.bus.fake.release();
        let updates = watch.updates();
        assert_eq!(finished(&updates), ["done"]);
        assert_eq!(keys(&updates), ["connecting", "connected"]);
        let answered = updates
            .iter()
            .position(|u| matches!(u, Update::Finished { .. }));
        let reconnecting = updates.iter().position(|u| matches!(u, Update::State(_)));
        assert!(answered < reconnecting, "{updates:?}");
        assert_eq!(target(&watch.bus, device), DeviceTarget::Allow);

        // and the retry was used up: the next request just runs
        watch.allow(2, device);
        let updates = watch.updates();
        assert_eq!(finished(&updates), ["done"]);
        assert_eq!(keys(&updates), [] as [&str; 0]);
    }

    #[test]
    fn retry_with_no_request_in_flight_connects_again_at_once() {
        let bus = TestBus::new(true, true);
        let mut watch = Loop::new(&bus, None);
        watch.send(Command::Retry);
        assert_eq!(keys(&watch.updates()), ["connecting", "connected"]);
    }

    #[test]
    fn an_owner_change_during_a_request_still_answers_it_not_running() {
        let bus = TestBus::new(true, true);
        let device = keyboard(&bus);
        let mut watch = Loop::new(&bus, None);
        watch.bus.fake.hold_next(Call::ApplyDevicePolicy);
        watch.allow(1, device);
        watch.send(Command::Retry);
        watch.updates();

        // the handles are void now, whatever was waiting
        watch.bus.stop();
        let updates = watch.updates();
        assert_eq!(finished(&updates), ["notRunning"]);
        assert_eq!(keys(&updates), ["notRunning"]);
        watch.bus.start();
        assert_eq!(keys(&watch.updates()), ["connecting", "connected"]);
    }
}

// #128: a device plugged in while connected comes as signals, with the same description
#[test]
fn a_device_plugged_in_that_cannot_be_read_is_listed_and_reported_blocked() {
    let bus = TestBus::new(true, true);
    let mut watch = Loop::new(&bus, None);
    let odd = bus.fake.plug_described("id 1234:5679 frobnicate 3");
    let updates = watch.updates();
    let listed = updates
        .iter()
        .rev()
        .find_map(|u| match u {
            Update::Devices(devices) => Some(devices.clone()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no list: {updates:?}"));
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].handle, odd);
    assert_eq!(
        listed[0].unreadable.as_deref(),
        Some("block id 1234:5679 frobnicate 3")
    );
    assert!(
        updates
            .iter()
            .any(|u| matches!(u, Update::Blocked { device, .. } if device.handle == odd)),
        "{updates:?}"
    );

    // allowed by its handle, the list follows and the text says what the daemon says now
    watch.allow(1, odd);
    let updates = watch.updates();
    assert_eq!(finished(&updates), ["done"]);
    let Some(Update::Devices(listed)) = updates.iter().find(|u| matches!(u, Update::Devices(_)))
    else {
        panic!("no list: {updates:?}");
    };
    assert_eq!(listed[0].target, crate::daemon::DeviceTarget::Allow);
    assert_eq!(
        listed[0].unreadable.as_deref(),
        Some("allow id 1234:5679 frobnicate 3")
    );
    let query = crate::rule::Rule::new(crate::rule::Target::Match);
    assert_eq!(
        futures_executor::block_on(bus.fake.list_devices(&query)).unwrap(),
        *listed,
        "as a new listing would give it"
    );
}

// #115: the daemon stops or restarts while usbguard-dbus keeps org.usbguard1
mod behind_the_bridge {
    use super::*;
    use crate::daemon::{Call, DeviceTarget, InsertedDevicePolicy};
    use crate::protection::{Values, hold_for};

    fn baselines(updates: &[Update]) -> Vec<(Values, Values)> {
        updates
            .iter()
            .filter_map(|u| match u {
                Update::Protection { now, baseline, .. } => Some((*now, *baseline)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_daemon_that_went_away_is_noticed_at_the_next_refresh_and_found_again_by_itself() {
        let bus = TestBus::new(true, true);
        let old = keyboard(&bus);
        let mut watch = Loop::new(&bus, None);
        watch.bus.bus().sleep_parks = true;

        watch.bus.fake.set_bridge_connected(false);
        assert_eq!(watch.updates(), [], "nothing on the bus says so");
        watch.send(Command::Refresh);
        let updates = watch.updates();
        assert_eq!(keys(&updates), ["notRunning", "connecting"]);
        assert!(!updates.iter().any(|u| matches!(u, Update::Rules(_))));

        // the daemon is back, on its configuration and with new handles
        watch.bus.fake.restart_behind_bridge();
        watch.bus.fake.set_bridge_connected(true);
        watch.bus.wake();
        let updates = watch.updates();
        assert_eq!(keys(&updates), ["connected"], "without Retry");
        let Some(Update::State(State::Connected { devices })) =
            updates.iter().find(|u| matches!(u, Update::State(_)))
        else {
            unreachable!("just checked");
        };
        assert_eq!(devices.len(), 1);
        assert_ne!(devices[0].handle, old, "the old daemon's handle is dropped");
        assert_eq!(
            baselines(&updates),
            [(Values::DEFAULT, Values::DEFAULT)],
            "fresh values"
        );
        assert!(updates.iter().any(|u| matches!(u, Update::Rules(Ok(_)))));
    }

    #[test]
    fn a_request_that_finds_the_daemon_gone_says_so_and_ends_the_session() {
        let bus = TestBus::new(true, true);
        let device = keyboard(&bus);
        let mut watch = Loop::new(&bus, None);
        watch.bus.fake.set_bridge_connected(false);
        watch.allow(1, device);
        let updates = watch.updates();
        assert_eq!(finished(&updates), ["notRunning"]);
        // the waits take no time here, so the bound is reached at once
        assert_eq!(keys(&updates), ["notRunning", "connecting", "notRunning"]);
        let answered = updates
            .iter()
            .position(|u| matches!(u, Update::Finished { .. }));
        let dropped = updates.iter().position(|u| matches!(u, Update::State(_)));
        assert!(answered < dropped, "the request is answered first");
    }

    #[test]
    fn a_request_in_flight_is_answered_when_a_refresh_finds_the_daemon_gone() {
        let bus = TestBus::new(true, true);
        let device = keyboard(&bus);
        let mut watch = Loop::new(&bus, None);
        watch.bus.bus().sleep_parks = true;
        watch.bus.fake.hold_next(Call::ApplyDevicePolicy);
        watch.allow(1, device);
        assert_eq!(finished(&watch.updates()), [] as [&str; 0], "waiting");

        watch.bus.fake.set_bridge_connected(false);
        watch.send(Command::Refresh);
        let updates = watch.updates();
        assert_eq!(finished(&updates), ["notRunning"]);
        assert_eq!(keys(&updates), ["notRunning", "connecting"]);
    }

    /// Paused, by a hold over a baseline that is not the daemon's configuration.
    fn paused() -> (TestBus, Values, Hold) {
        let baseline = Values {
            inserted: InsertedDevicePolicy::Reject,
            implicit: DeviceTarget::Block,
        };
        let bus = TestBus::new(true, true);
        for change in [
            Parameter::InsertedDevicePolicy(baseline.inserted),
            Parameter::ImplicitPolicyTarget(DeviceTarget::Allow),
        ] {
            futures_executor::block_on(bus.fake.set_parameter(change)).unwrap();
        }
        (bus, baseline, hold_for(baseline, Some(u64::MAX), false))
    }

    #[test]
    fn a_hold_the_daemon_still_has_keeps_its_baseline() {
        let (bus, baseline, hold) = paused();
        let mut watch = Loop::new(&bus, Some(hold));
        watch.bus.bus().sleep_parks = true;
        // only the bridge lost the daemon for a moment: the daemon kept its values
        watch.bus.fake.set_bridge_connected(false);
        watch.send(Command::Refresh);
        watch.updates();
        watch.bus.fake.set_bridge_connected(true);
        watch.bus.wake();
        let paused = Values {
            implicit: DeviceTarget::Allow,
            ..baseline
        };
        assert_eq!(baselines(&watch.updates()), [(paused, baseline)]);
    }

    #[test]
    fn a_hold_the_daemon_no_longer_has_is_forgotten() {
        let (bus, _, hold) = paused();
        let mut watch = Loop::new(&bus, Some(hold));
        watch.bus.bus().sleep_parks = true;
        watch.bus.fake.set_bridge_connected(false);
        watch.send(Command::Refresh);
        watch.updates();
        watch.bus.fake.restart_behind_bridge();
        watch.bus.fake.set_bridge_connected(true);
        watch.bus.wake();
        // the daemon is on its configuration, which is the baseline now
        assert_eq!(
            baselines(&watch.updates()),
            [(Values::DEFAULT, Values::DEFAULT)]
        );
    }
}

mod live {
    use super::*;
    use crate::daemon::{Call, DeviceTarget, Failure};
    use crate::devices::{Action, Outcome, Request};

    struct Live {
        pool: LocalPool,
        bus: TestBus,
        commands: UnboundedSender<Command>,
        updates: Rc<RefCell<Vec<Update>>>,
    }

    impl Live {
        fn new(bus: &TestBus) -> Self {
            let mut pool = LocalPool::new();
            let (commands, receiver) = unbounded();
            let updates = Rc::new(RefCell::new(Vec::new()));
            let (seen, owned) = (Rc::clone(&updates), bus.clone());
            pool.spawner()
                .spawn_local(async move {
                    run_with(&owned, receiver, |u| seen.borrow_mut().push(u)).await;
                })
                .unwrap();
            pool.run_until_stalled();
            Self {
                pool,
                bus: bus.clone(),
                commands,
                updates,
            }
        }

        fn updates(&mut self) -> Vec<Update> {
            self.pool.run_until_stalled();
            std::mem::take(&mut *self.updates.borrow_mut())
        }

        fn act(&self, ticket: u64, device: DeviceHandle, action: Action, confirmed: bool) {
            let request = Request {
                ticket,
                device,
                action,
                confirmed,
            };
            self.commands.unbounded_send(Command::Act(request)).unwrap();
        }
    }

    fn last_devices(updates: &[Update]) -> Vec<Device> {
        updates
            .iter()
            .rev()
            .find_map(|u| match u {
                Update::Devices(devices) => Some(devices.clone()),
                _ => None,
            })
            .expect("a device update")
    }

    fn finished(updates: &[Update]) -> Vec<(u64, Outcome)> {
        updates
            .iter()
            .filter_map(|u| match u {
                Update::Finished { request, outcome } => Some((request.ticket, outcome.clone())),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn plugging_and_unplugging_updates_the_list_without_asking() {
        let bus = TestBus::new(true, true);
        let mut live = Live::new(&bus);
        live.updates();
        let handle = keyboard(&bus);
        let devices = last_devices(&live.updates());
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].handle, handle);
        bus.fake.unplug(handle);
        assert_eq!(last_devices(&live.updates()).len(), 0);
    }

    #[test]
    fn a_request_runs_and_the_list_follows_the_daemon() {
        let bus = TestBus::new(true, true);
        let handle = keyboard(&bus);
        let mut live = Live::new(&bus);
        live.updates();
        live.act(7, handle, Action::Allow, false);
        let updates = live.updates();
        assert_eq!(finished(&updates), [(7, Outcome::Done)]);
        assert_eq!(last_devices(&updates)[0].target, DeviceTarget::Allow);
    }

    #[test]
    fn a_denied_request_ends_with_the_denial_and_the_list_is_unchanged() {
        let bus = TestBus::new(true, true);
        let handle = keyboard(&bus);
        let mut live = Live::new(&bus);
        live.updates();
        bus.fake
            .fail_next(Call::ApplyDevicePolicy, Failure::PolkitDenied);
        live.act(1, handle, Action::Allow, false);
        let updates = live.updates();
        assert_eq!(
            finished(&updates),
            [(
                1,
                Outcome::Failed {
                    error: Error::NotAuthorized,
                    policy_changed: false
                }
            )]
        );
        assert!(!updates.iter().any(|u| matches!(u, Update::Devices(_))));
    }

    #[test]
    fn a_request_without_a_daemon_is_answered_not_dropped() {
        let bus = TestBus::new(true, false);
        let mut live = Live::new(&bus);
        live.updates();
        live.act(3, DeviceHandle(1), Action::Allow, false);
        let answered = finished(&live.updates());
        assert!(matches!(
            answered[..],
            [(
                3,
                Outcome::Failed {
                    error: Error::NotRunning,
                    ..
                }
            )]
        ));
        live.bus.start();
        live.updates();
        live.act(4, DeviceHandle(1234), Action::Allow, false);
        assert_eq!(finished(&live.updates()), [(4, Outcome::Gone)]);
    }

    #[test]
    fn restarting_the_daemon_lists_again_with_new_handles() {
        let bus = TestBus::new(true, true);
        let old = keyboard(&bus);
        let mut live = Live::new(&bus);
        live.updates();
        live.bus.stop();
        live.bus.start();
        let updates = live.updates();
        let connected = updates
            .iter()
            .rev()
            .find_map(|u| match u {
                Update::State(State::Connected { devices }) => Some(devices.clone()),
                _ => None,
            })
            .expect("connected again");
        assert_ne!(connected[0].handle, old);
    }

    fn policy_updates(updates: &[Update]) -> Vec<bool> {
        updates
            .iter()
            .filter_map(|u| match u {
                Update::Policy { empty } => Some(*empty),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn an_empty_policy_is_reported_just_before_the_connected_state() {
        let bus = TestBus::new(true, true);
        let mut live = Live::new(&bus);
        let updates = live.updates();
        assert_eq!(policy_updates(&updates), [true]);
        let at = |wanted: fn(&Update) -> bool| updates.iter().position(wanted).unwrap();
        assert_eq!(
            at(|u| matches!(u, Update::Policy { .. })) + 1,
            at(|u| matches!(u, Update::State(State::Connected { .. })))
        );
    }

    #[test]
    fn a_policy_with_rules_is_not_empty_and_retry_reads_it_again() {
        let bus = TestBus::new(true, true);
        let mut live = Live::new(&bus);
        assert_eq!(policy_updates(&live.updates()), [true]);
        let rule = crate::rule::parse_rule("allow id 046d:c31c").unwrap();
        futures_executor::block_on(bus.fake.append_rule(
            &rule,
            crate::daemon::Position::Last,
            false,
        ))
        .unwrap();
        live.commands.unbounded_send(Command::Retry).unwrap();
        assert_eq!(policy_updates(&live.updates()), [false]);
    }

    #[test]
    fn a_stopped_daemon_is_never_asked_for_its_policy() {
        let bus = TestBus::new(true, false);
        let mut live = Live::new(&bus);
        assert_eq!(policy_updates(&live.updates()).len(), 0);
    }
}

mod rules {
    use super::*;
    use crate::daemon::{Call, Daemon, DeviceTarget, Failure, RuleId};
    use crate::devices::{Action, Outcome};
    use crate::rule::parse_rule;
    use crate::rules_view::{Removal, RemoveOutcome};
    use futures_executor::block_on;

    pub(super) struct Watch {
        pool: LocalPool,
        bus: TestBus,
        commands: UnboundedSender<Command>,
        updates: Rc<RefCell<Vec<Update>>>,
    }

    impl Watch {
        pub(super) fn new(bus: &TestBus) -> Self {
            let pool = LocalPool::new();
            let (commands, receiver) = unbounded();
            let updates = Rc::new(RefCell::new(Vec::new()));
            let (seen, owned) = (Rc::clone(&updates), bus.clone());
            pool.spawner()
                .spawn_local(async move {
                    run_with(&owned, receiver, |u| seen.borrow_mut().push(u)).await;
                })
                .unwrap();
            Self {
                pool,
                bus: bus.clone(),
                commands,
                updates,
            }
        }

        /// Connected and listed, with those updates read.
        fn settled(bus: &TestBus) -> Self {
            let mut watch = Self::new(bus);
            watch.updates();
            watch
        }

        pub(super) fn updates(&mut self) -> Vec<Update> {
            self.pool.run_until_stalled();
            std::mem::take(&mut *self.updates.borrow_mut())
        }

        pub(super) fn send(&self, command: Command) {
            self.commands.unbounded_send(command).unwrap();
        }
    }

    pub(super) fn listings(updates: &[Update]) -> Vec<Result<Vec<RuleLine>, Error>> {
        updates
            .iter()
            .filter_map(|u| match u {
                Update::Rules(rules) => Some(rules.clone()),
                _ => None,
            })
            .collect()
    }

    fn texts(listing: &Result<Vec<RuleLine>, Error>) -> Vec<String> {
        listing
            .as_ref()
            .unwrap()
            .iter()
            .map(|l| l.text.clone())
            .collect()
    }

    fn removal(ticket: u64, line: &RuleLine) -> Removal {
        Removal {
            ticket,
            id: line.id,
            text: line.text.clone(),
            confirmed: false,
        }
    }

    fn lines(bus: &TestBus) -> Vec<RuleLine> {
        block_on(bus.fake.list_rule_lines(None)).unwrap()
    }

    fn bus_with_rules() -> TestBus {
        let bus = TestBus::new(true, true);
        let fake = bus.fake.clone().with_rule_file(vec![
            parse_rule("block id dead:beef").unwrap(),
            parse_rule("allow id 1234:5678").unwrap(),
        ]);
        TestBus { fake, ..bus }
    }

    #[test]
    fn the_rules_are_listed_on_connecting_after_the_state() {
        let bus = bus_with_rules();
        let mut watch = Watch::new(&bus);
        let updates = watch.updates();
        let connected = updates
            .iter()
            .position(|u| matches!(u, Update::State(State::Connected { .. })))
            .expect("connected");
        let listed = updates
            .iter()
            .position(|u| matches!(u, Update::Rules(_)))
            .expect("listed");
        assert!(connected < listed);
        assert_eq!(
            texts(&listings(&updates)[0]),
            ["block id dead:beef", "allow id 1234:5678"]
        );
    }

    #[test]
    fn a_rule_added_elsewhere_shows_on_the_next_refresh_and_not_before() {
        let bus = bus_with_rules();
        let mut watch = Watch::settled(&bus);
        block_on(bus.fake.append_rule(
            &parse_rule("reject id 0000:0001").unwrap(),
            crate::daemon::Position::Last,
            false,
        ))
        .unwrap();
        assert!(
            listings(&watch.updates()).is_empty(),
            "the daemon says nothing"
        );
        watch.send(Command::Refresh);
        let listed = listings(&watch.updates());
        assert_eq!(listed.len(), 1);
        assert_eq!(texts(&listed[0]).last().unwrap(), "reject id 0000:0001");
    }

    fn block_keyboard(other_inputs: usize) -> Outcome {
        let bus = TestBus::new(true, true);
        bus.bus().other_inputs = other_inputs;
        let handle = keyboard(&bus);
        block_on(
            bus.fake
                .apply_device_policy(handle, DeviceTarget::Allow, false),
        )
        .unwrap();
        let mut watch = Watch::settled(&bus);
        watch.send(Command::Act(Request {
            ticket: 1,
            device: handle,
            action: Action::Block,
            confirmed: false,
        }));
        watch
            .updates()
            .into_iter()
            .find_map(|u| match u {
                Update::Finished { outcome, .. } => Some(outcome),
                _ => None,
            })
            .expect("finished")
    }

    #[test]
    fn blocking_the_only_keyboard_asks_unless_a_built_in_one_remains() {
        assert!(matches!(
            block_keyboard(0),
            Outcome::NeedsConfirmation { .. }
        ));
        assert!(matches!(block_keyboard(1), Outcome::Done));
    }

    #[test]
    fn a_device_request_that_ends_lists_the_rules_again() {
        let bus = TestBus::new(true, true);
        let handle = keyboard(&bus);
        let mut watch = Watch::settled(&bus);
        watch.send(Command::Act(Request {
            ticket: 1,
            device: handle,
            action: Action::AllowAlways { only_port: false },
            confirmed: false,
        }));
        let updates = watch.updates();
        assert!(updates.iter().any(|u| matches!(
            u,
            Update::Finished {
                outcome: Outcome::Done,
                ..
            }
        )));
        let listed = listings(&updates);
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].as_ref().unwrap().len(), 1);
    }

    #[test]
    fn a_removal_runs_reports_and_the_list_follows() {
        let bus = bus_with_rules();
        let mut watch = Watch::settled(&bus);
        let first = lines(&bus)[0].clone();
        watch.send(Command::Remove(removal(5, &first)));
        let updates = watch.updates();
        let done: Vec<_> = updates
            .iter()
            .filter_map(|u| match u {
                Update::Removed { removal, outcome } => Some((removal.ticket, outcome.clone())),
                _ => None,
            })
            .collect();
        assert_eq!(done, [(5, RemoveOutcome::Done)]);
        assert_eq!(texts(&listings(&updates)[0]), ["allow id 1234:5678"]);
    }

    #[test]
    fn a_denied_removal_is_reported_and_the_list_is_made_again_anyway() {
        let bus = bus_with_rules();
        let mut watch = Watch::settled(&bus);
        let first = lines(&bus)[0].clone();
        bus.fake.fail_next(Call::RemoveRule, Failure::PolkitDenied);
        watch.send(Command::Remove(removal(1, &first)));
        let updates = watch.updates();
        assert!(updates.iter().any(|u| matches!(
            u,
            Update::Removed {
                outcome: RemoveOutcome::Failed(Error::NotAuthorized),
                ..
            }
        )));
        assert_eq!(texts(&listings(&updates)[0]).len(), 2);
    }

    #[test]
    fn one_request_at_a_time_a_second_is_busy() {
        let bus = bus_with_rules();
        let handle = keyboard(&bus);
        let mut watch = Watch::settled(&bus);
        let first = lines(&bus)[0].clone();
        watch.send(Command::Act(Request {
            ticket: 1,
            device: handle,
            action: Action::Allow,
            confirmed: false,
        }));
        watch.send(Command::Remove(removal(2, &first)));
        let updates = watch.updates();
        assert!(updates.iter().any(|u| matches!(
            u,
            Update::Removed {
                outcome: RemoveOutcome::Busy,
                ..
            }
        )));
        assert_eq!(lines(&bus).len(), 2);
    }

    #[test]
    fn without_a_daemon_a_removal_is_answered_and_a_refresh_is_ignored() {
        let bus = TestBus::new(true, false);
        let mut watch = Watch::settled(&bus);
        watch.send(Command::Refresh);
        watch.send(Command::Remove(Removal {
            ticket: 9,
            id: RuleId(1),
            text: String::new(),
            confirmed: false,
        }));
        let updates = watch.updates();
        assert_eq!(listings(&updates).len(), 0);
        assert!(updates.iter().any(|u| matches!(
            u,
            Update::Removed {
                outcome: RemoveOutcome::Failed(Error::NotRunning),
                ..
            }
        )));
    }

    #[test]
    fn a_listing_that_fails_is_reported_and_the_next_one_works() {
        let bus = bus_with_rules();
        let mut watch = Watch::settled(&bus);
        // a denied read at connecting is the ReadsDenied state; later it is only a failed listing
        bus.fake.fail_next(Call::ListRules, Failure::PolkitDenied);
        watch.send(Command::Refresh);
        let first = listings(&watch.updates());
        assert_eq!(first[0], Err(Error::NotAuthorized));
        watch.send(Command::Refresh);
        assert_eq!(texts(&listings(&watch.updates())[0]).len(), 2);
    }

    #[test]
    fn restarting_the_daemon_lists_the_rules_again() {
        let bus = bus_with_rules();
        let mut watch = Watch::settled(&bus);
        watch.bus.stop();
        watch.bus.start();
        let updates = watch.updates();
        assert_eq!(texts(&listings(&updates)[0]).len(), 2);
    }
}

/// The active preset (#23) as the app tracks it from the loop's listings.
mod active {
    use super::rules::{Watch, listings};
    use super::*;
    use crate::active::{Heard, Status, Tracker};
    use crate::daemon::{Daemon, Position};
    use crate::devices::{Action, Outcome, Request};
    use crate::presets::Presets;
    use crate::rule::parse_rule;
    use crate::store::{File, State as Stored};
    use futures_executor::block_on;

    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Dir(std::path::PathBuf);

    impl Dir {
        fn new() -> Self {
            static COUNT: AtomicUsize = AtomicUsize::new(0);
            Self(std::env::temp_dir().join(format!(
                "usbguard-gui-drift-{}-{}",
                std::process::id(),
                COUNT.fetch_add(1, Ordering::Relaxed)
            )))
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    const RULES: [&str; 2] = ["block id dead:beef", "allow id 1234:5678"];

    /// A connected loop over a daemon with RULES, and a preset of RULES that is active.
    fn setup(dir: &Dir) -> (TestBus, Watch, Presets, Tracker) {
        let bus = TestBus::new(true, true);
        let fake = bus
            .fake
            .clone()
            .with_rule_file(RULES.iter().map(|r| parse_rule(r).unwrap()).collect());
        let bus = TestBus { fake, ..bus };
        let mut presets = Presets::open(Some(dir.0.join("presets")));
        let id = presets.create("Desk", &RULES.join("\n")).unwrap();
        let mut tracker = Tracker::new(File::<Stored>::open(Some(dir.0.join("state.toml"))));
        tracker.set_active(None, true);
        tracker
            .applied(&id, &Ok::<(), crate::active::Failure>(()))
            .unwrap();
        let watch = Watch::new(&bus);
        (bus, watch, presets, tracker)
    }

    /// Feeds the loop's updates to the tracker in order, as the app does.
    fn hear(tracker: &mut Tracker, presets: &mut Presets, updates: Vec<Update>) -> Vec<Heard> {
        let mut heard = Vec::new();
        for update in updates {
            match update {
                Update::Rules(listing) => heard.push(tracker.listed(listing.ok(), presets)),
                Update::Finished { request, outcome } => {
                    if matches!(request.action, Action::AllowAlways { .. }) {
                        tracker.allow_always_ended(!matches!(
                            outcome,
                            Outcome::Busy | Outcome::Gone | Outcome::NeedsConfirmation { .. }
                        ));
                    }
                }
                Update::State(State::Connected { .. }) => {}
                Update::State(_) => heard.push(tracker.listed(None, presets)),
                _ => {}
            }
        }
        heard
    }

    #[test]
    fn a_rule_added_with_the_cli_is_drift_within_one_poll() {
        let dir = Dir::new();
        let (bus, mut watch, mut presets, mut tracker) = setup(&dir);
        hear(&mut tracker, &mut presets, watch.updates());
        assert_eq!(tracker.status(&presets), Status::Active);
        // usbguard append-rule, behind the app's back
        block_on(bus.fake.append_rule(
            &parse_rule("allow id 0000:0001").unwrap(),
            Position::Last,
            false,
        ))
        .unwrap();
        watch.send(Command::Refresh);
        hear(&mut tracker, &mut presets, watch.updates());
        assert_eq!(tracker.status(&presets), Status::Modified);
        assert_eq!(
            presets.presets()[0].rule_count(),
            2,
            "drift is not absorbed"
        );
    }

    #[test]
    fn polling_writes_nothing_and_prompts_for_nothing() {
        let dir = Dir::new();
        let (bus, mut watch, mut presets, mut tracker) = setup(&dir);
        hear(&mut tracker, &mut presets, watch.updates());
        let saves = bus.fake.save_count();
        let rules = bus.fake.rule_file();
        for _ in 0..3 {
            watch.send(Command::Refresh);
        }
        let updates = watch.updates();
        assert!(
            updates.iter().all(|u| matches!(u, Update::Rules(Ok(_)))),
            "{updates:?}"
        );
        hear(&mut tracker, &mut presets, updates);
        assert_eq!(bus.fake.save_count(), saves);
        assert_eq!(bus.fake.rule_file(), rules);
        assert_eq!(tracker.status(&presets), Status::Active);
    }

    #[test]
    fn polling_stops_while_not_connected() {
        let dir = Dir::new();
        let (bus, mut watch, mut presets, mut tracker) = setup(&dir);
        hear(&mut tracker, &mut presets, watch.updates());
        bus.stop();
        hear(&mut tracker, &mut presets, watch.updates());
        assert_eq!(tracker.status(&presets), Status::Unknown);
        watch.send(Command::Refresh);
        let updates = watch.updates();
        assert!(listings(&updates).is_empty(), "{updates:?}");
    }

    #[test]
    fn allow_always_adds_its_rule_to_the_active_preset() {
        let dir = Dir::new();
        let (bus, mut watch, mut presets, mut tracker) = setup(&dir);
        let handle = keyboard(&bus);
        hear(&mut tracker, &mut presets, watch.updates());
        tracker.allow_always_started(&presets);
        watch.send(Command::Act(Request {
            ticket: 1,
            device: handle,
            action: Action::AllowAlways { only_port: false },
            confirmed: false,
        }));
        let heard = hear(&mut tracker, &mut presets, watch.updates());
        assert!(heard.contains(&Heard::Absorbed), "{heard:?}");
        assert_eq!(tracker.status(&presets), Status::Active);
        assert_eq!(presets.presets()[0].rule_count(), 3);
    }
}

mod protection {
    use super::*;
    use crate::daemon::{DeviceTarget, InsertedDevicePolicy};
    use crate::protection::{HelperCall, Outcome, Protection, Request, Values, Wanted};

    struct Watch {
        pool: LocalPool,
        bus: TestBus,
        commands: UnboundedSender<Command>,
        updates: Rc<RefCell<Vec<Update>>>,
    }

    impl Watch {
        fn new(bus: &TestBus) -> Self {
            let mut pool = LocalPool::new();
            let (commands, receiver) = unbounded();
            let updates = Rc::new(RefCell::new(Vec::new()));
            let (seen, owned) = (Rc::clone(&updates), bus.clone());
            pool.spawner()
                .spawn_local(async move {
                    run_with(&owned, receiver, |u| seen.borrow_mut().push(u)).await;
                })
                .unwrap();
            pool.run_until_stalled();
            Self {
                pool,
                bus: bus.clone(),
                commands,
                updates,
            }
        }

        fn updates(&mut self) -> Vec<Update> {
            self.pool.run_until_stalled();
            std::mem::take(&mut *self.updates.borrow_mut())
        }

        fn protect(
            &mut self,
            ticket: u64,
            wanted: Wanted,
            confirmed: bool,
            unattended: bool,
        ) -> Vec<Update> {
            let request = Request {
                ticket,
                wanted,
                confirmed,
                unattended,
                check_only: false,
            };
            self.commands
                .unbounded_send(Command::Protect(request))
                .unwrap();
            self.updates()
        }

        fn set(&self, change: Parameter) {
            futures_executor::block_on(self.bus.fake.set_parameter(change)).unwrap();
        }

        /// Asks the Helper for `call`, as the keeper does.
        fn helper(&mut self, ticket: u64, call: HelperCall, unattended: bool) -> Vec<Update> {
            let request = Request {
                ticket,
                wanted: if call == HelperCall::LockForScreen {
                    Wanted::Locked
                } else if matches!(call, HelperCall::Pause(_)) {
                    Wanted::Paused
                } else {
                    Wanted::Protected
                },
                confirmed: true,
                unattended,
                check_only: false,
            };
            self.commands
                .unbounded_send(Command::Helper { request, call })
                .unwrap();
            self.updates()
        }
    }

    fn bus(helper: Option<bool>) -> TestBus {
        let bus = TestBus::new(true, true);
        bus.bus().helper = helper;
        bus
    }

    /// The states the updates show, in order.
    fn states(updates: &[Update]) -> Vec<Protection> {
        updates
            .iter()
            .filter_map(|u| match u {
                Update::Protection { now, baseline, .. } => Some(Protection::of(*now, *baseline)),
                _ => None,
            })
            .collect()
    }

    fn outcome(updates: &[Update]) -> Outcome {
        updates
            .iter()
            .find_map(|u| match u {
                Update::Protected { outcome, .. } => Some(outcome.clone()),
                _ => None,
            })
            .expect("the request ended")
    }

    fn values(bus: &TestBus) -> Values {
        futures_executor::block_on(super::super::read_values(&bus.fake)).unwrap()
    }

    #[test]
    fn connecting_reports_the_state_and_whether_the_helper_is_installed() {
        let mut watch = Watch::new(&bus(Some(true)));
        let updates = watch.updates();
        assert_eq!(states(&updates), [Protection::Protected]);
        assert!(
            updates
                .iter()
                .any(|u| matches!(u, Update::Protection { helper: true, .. }))
        );
        let mut without = Watch::new(&bus(None));
        assert!(
            without
                .updates()
                .iter()
                .any(|u| matches!(u, Update::Protection { helper: false, .. }))
        );
    }

    #[test]
    fn a_change_made_elsewhere_is_followed() {
        let mut watch = Watch::new(&bus(None));
        watch.updates();
        watch.set(Parameter::InsertedDevicePolicy(InsertedDevicePolicy::Block));
        assert_eq!(states(&watch.updates()), [Protection::Locked]);
        watch.set(Parameter::ImplicitPolicyTarget(DeviceTarget::Allow));
        assert_eq!(states(&watch.updates()), [Protection::Custom]);
        watch.set(Parameter::InsertedDevicePolicy(
            InsertedDevicePolicy::ApplyPolicy,
        ));
        assert_eq!(states(&watch.updates()), [Protection::Paused]);
    }

    // #117: what the signals brought so far can be behind the daemon
    #[test]
    fn a_request_starts_from_the_daemons_values_not_the_last_ones_heard() {
        let mut watch = Watch::new(&bus(None));
        watch.updates();
        // Locked, set elsewhere, and its signal has not arrived
        watch.bus.fake.hold_signals();
        watch.set(Parameter::InsertedDevicePolicy(InsertedDevicePolicy::Block));
        assert_eq!(states(&watch.updates()), [], "not heard yet");

        let back = watch.protect(1, Wanted::Protected, false, false);
        assert_eq!(outcome(&back), Outcome::Done);
        assert_eq!(values(&watch.bus), Values::DEFAULT, "back at the baseline");
    }

    #[test]
    fn two_requests_back_to_back_leave_the_daemon_where_the_second_asked() {
        let mut watch = Watch::new(&bus(Some(true)));
        watch.updates();
        // the first ends before the signal for its own change is taken in
        watch.bus.fake.hold_signals();
        assert_eq!(
            outcome(&watch.protect(1, Wanted::Locked, true, false)),
            Outcome::Done
        );
        assert_eq!(
            outcome(&watch.protect(2, Wanted::Protected, false, false)),
            Outcome::Done
        );
        assert_eq!(values(&watch.bus), Values::DEFAULT);
        watch.bus.fake.release_signals();
        assert_eq!(
            states(&watch.updates()),
            [Protection::Locked, Protection::Protected]
        );
    }

    #[test]
    fn a_request_whose_read_fails_fails_with_that_error_and_writes_nothing() {
        let mut watch = Watch::new(&bus(Some(true)));
        watch.updates();
        watch.bus.fake.not_ready_for(1);
        assert_eq!(
            outcome(&watch.protect(1, Wanted::Locked, true, false)),
            Outcome::Failed(Error::NotReady)
        );
        assert_eq!(values(&watch.bus), Values::DEFAULT);
    }

    // an inactive session may not read by default, and an administrator may still let it use the
    // helper: the last values heard are what there is to go by
    #[test]
    fn a_request_whose_read_is_denied_goes_by_the_last_values_heard() {
        let mut watch = Watch::new(&bus(Some(true)));
        watch.updates();
        watch.set(Parameter::ImplicitPolicyTarget(DeviceTarget::Allow));
        assert_eq!(states(&watch.updates()), [Protection::Paused]);
        watch.bus.fake.fail_next(
            crate::daemon::Call::GetParameter,
            crate::daemon::Failure::PolkitDenied,
        );
        // unattended: Paused ends through the helper, from the values heard
        let ended = watch.protect(1, Wanted::Protected, false, true);
        assert_eq!(outcome(&ended), Outcome::Done);
        assert_eq!(values(&watch.bus), Values::DEFAULT);
    }

    #[test]
    fn a_check_only_request_still_writes_nothing() {
        let mut watch = Watch::new(&bus(Some(true)));
        watch.updates();
        watch.bus.fake.hold_signals();
        watch.set(Parameter::ImplicitPolicyTarget(DeviceTarget::Allow));
        let paused = values(&watch.bus);
        for wanted in [Wanted::Protected, Wanted::Locked] {
            watch
                .commands
                .unbounded_send(Command::Protect(Request {
                    ticket: 1,
                    wanted,
                    confirmed: false,
                    unattended: false,
                    check_only: true,
                }))
                .unwrap();
            assert_eq!(outcome(&watch.updates()), Outcome::Done);
            assert_eq!(values(&watch.bus), paused);
        }
    }

    #[test]
    fn locked_and_back_work_unattended_through_the_helper() {
        let mut watch = Watch::new(&bus(Some(true)));
        watch.updates();
        let locked = watch.protect(1, Wanted::Locked, true, true);
        assert_eq!(outcome(&locked), Outcome::Done);
        assert_eq!(states(&locked).last(), Some(&Protection::Locked));
        let back = watch.protect(2, Wanted::Protected, false, true);
        assert_eq!(outcome(&back), Outcome::Done);
        assert_eq!(values(&watch.bus), Values::DEFAULT);
    }

    #[test]
    fn unattended_without_the_helper_changes_nothing() {
        let mut watch = Watch::new(&bus(None));
        watch.updates();
        let updates = watch.protect(1, Wanted::Locked, true, true);
        assert_eq!(outcome(&updates), Outcome::NoHelper);
        assert_eq!(values(&watch.bus), Values::DEFAULT);
        let mut refused = Watch::new(&bus(Some(false)));
        refused.updates();
        assert_eq!(
            outcome(&refused.protect(1, Wanted::Locked, true, true)),
            Outcome::NoHelper
        );
    }

    #[test]
    fn attended_changes_fall_back_to_the_daemon_and_paused_always_does() {
        let mut watch = Watch::new(&bus(None));
        watch.updates();
        assert_eq!(
            outcome(&watch.protect(1, Wanted::Locked, true, false)),
            Outcome::Done
        );
        let paused = watch.protect(2, Wanted::Paused, false, false);
        assert_eq!(outcome(&paused), Outcome::Done);
        assert_eq!(states(&paused).last(), Some(&Protection::Paused));
        // the helper refuses to pause, so an unattended request cannot
        let mut helped = Watch::new(&bus(Some(true)));
        helped.updates();
        assert_eq!(
            outcome(&helped.protect(1, Wanted::Paused, false, true)),
            Outcome::NoHelper
        );
    }

    #[test]
    fn a_denied_prompt_is_reported() {
        let mut watch = Watch::new(&bus(None));
        watch.updates();
        watch.bus.fake.fail_next(
            crate::daemon::Call::SetParameter,
            crate::daemon::Failure::PolkitDenied,
        );
        let updates = watch.protect(1, Wanted::Paused, false, false);
        assert_eq!(outcome(&updates), Outcome::Failed(Error::NotAuthorized));
        assert_eq!(values(&watch.bus), Values::DEFAULT);
    }

    #[test]
    fn locked_asks_first_when_the_only_keyboard_is_usb() {
        let bus = bus(Some(true));
        let handle = keyboard(&bus);
        futures_executor::block_on(bus.fake.apply_device_policy(
            handle,
            DeviceTarget::Allow,
            false,
        ))
        .unwrap();
        let mut watch = Watch::new(&bus);
        watch.updates();
        let asked = watch.protect(1, Wanted::Locked, false, false);
        assert!(
            matches!(outcome(&asked), Outcome::NeedsConfirmation { ref names, .. } if names.len() == 1)
        );
        assert_eq!(values(&watch.bus), Values::DEFAULT);
        watch.bus.bus().other_inputs = 1;
        assert_eq!(
            outcome(&watch.protect(2, Wanted::Locked, false, false)),
            Outcome::Done
        );
    }

    #[test]
    fn the_baseline_survives_a_reconnect_but_is_taken_again_on_a_new_owner() {
        let mut watch = Watch::new(&bus(Some(true)));
        watch.updates();
        watch.protect(1, Wanted::Locked, true, false);
        watch.commands.unbounded_send(Command::Retry).unwrap();
        assert_eq!(states(&watch.updates()), [Protection::Locked]);
        watch.bus.stop();
        watch.bus.start();
        // a new owner of org.usbguard1 with no hold: the values found are the baseline. The fake keeps
        // its values, as the daemon does when only usbguard-dbus restarted, so a Locked chosen by
        // hand reads as Protected; a daemon that restarted would be back to its configuration.
        assert_eq!(states(&watch.updates()), [Protection::Protected]);
    }

    #[test]
    fn paused_ends_with_nobody_there_through_the_helper() {
        let mut watch = Watch::new(&bus(Some(true)));
        watch.updates();
        assert_eq!(
            outcome(&watch.protect(1, Wanted::Paused, false, false)),
            Outcome::Done
        );
        let ended = watch.protect(2, Wanted::Protected, false, true);
        assert_eq!(outcome(&ended), Outcome::Done);
        assert_eq!(states(&ended).last(), Some(&Protection::Protected));
        assert_eq!(values(&watch.bus), Values::DEFAULT);
    }

    #[test]
    fn paused_goes_through_the_helper_only_and_leaves_locked_first() {
        let mut watch = Watch::new(&bus(Some(true)));
        watch.updates();
        watch.set(Parameter::InsertedDevicePolicy(InsertedDevicePolicy::Block));
        watch.updates();
        let saves = watch.bus.fake.save_count();
        let paused = watch.helper(1, HelperCall::Pause(15), false);
        assert_eq!(outcome(&paused), Outcome::Done);
        assert_eq!(states(&paused).last(), Some(&Protection::Paused));
        assert!(watch.bus.held.lock().unwrap().state.hold.is_some());
        assert_eq!(watch.bus.fake.save_count(), saves);
    }

    #[test]
    fn paused_is_never_unattended_nor_without_the_helper() {
        let mut watch = Watch::new(&bus(Some(true)));
        watch.updates();
        assert_eq!(
            outcome(&watch.helper(1, HelperCall::Pause(5), true)),
            Outcome::NoHelper
        );
        let mut without = Watch::new(&bus(None));
        without.updates();
        assert_eq!(
            outcome(&without.helper(1, HelperCall::Pause(5), false)),
            Outcome::NoHelper
        );
        assert_eq!(values(&watch.bus), Values::DEFAULT);
        assert_eq!(values(&without.bus), Values::DEFAULT);
    }

    #[test]
    fn a_helper_call_waits_its_turn() {
        let mut watch = Watch::new(&bus(Some(true)));
        watch.updates();
        let stick = keyboard(&watch.bus);
        watch.updates();
        watch
            .commands
            .unbounded_send(Command::Act(crate::devices::Request {
                ticket: 9,
                device: stick,
                action: crate::devices::Action::Allow,
                confirmed: false,
            }))
            .unwrap();
        // the device request is still running when the Helper's call comes
        watch
            .commands
            .unbounded_send(Command::Helper {
                request: Request {
                    ticket: 1,
                    wanted: Wanted::Protected,
                    confirmed: true,
                    unattended: true,
                    check_only: false,
                },
                call: HelperCall::EndPaused,
            })
            .unwrap();
        assert!(watch.updates().iter().any(|u| matches!(
            u,
            Update::Protected {
                outcome: Outcome::Busy,
                ..
            }
        )));
    }

    #[test]
    fn what_paused_let_in_is_found_from_the_ids_present_when_it_began() {
        let mut watch = Watch::new(&bus(Some(true)));
        watch.updates();
        let before = keyboard(&watch.bus);
        let blocked = watch
            .bus
            .fake
            .plug(PluggedDevice::new(0x1111, 0x0001, "Blocked"));
        watch.set(Parameter::ImplicitPolicyTarget(DeviceTarget::Allow));
        let after = watch
            .bus
            .fake
            .plug(PluggedDevice::new(0x2222, 0x0002, "After"));
        futures_executor::block_on(watch.bus.fake.apply_device_policy(
            before,
            DeviceTarget::Allow,
            false,
        ))
        .unwrap();
        watch.updates();
        watch
            .commands
            .unbounded_send(Command::FindLetIn(vec![before.0, blocked.0]))
            .unwrap();
        let found: Vec<_> = watch
            .updates()
            .into_iter()
            .filter_map(|u| match u {
                Update::FoundLetIn(found) => Some(found),
                _ => None,
            })
            .collect();
        assert_eq!(found, [vec![after]]);
    }

    #[test]
    fn a_hold_named_after_connecting_judges_the_state_by_its_baseline() {
        let bus = bus(Some(true));
        futures_executor::block_on(crate::protect::Tightener::pause(&bus.root_helper(), 5))
            .unwrap();
        let hold = bus.held.lock().unwrap().state.hold.clone();
        let mut watch = Watch::new(&bus);
        assert_eq!(
            states(&watch.updates()),
            [Protection::Custom],
            "an allowing baseline, until the hold is known"
        );
        watch.commands.unbounded_send(Command::Hold(hold)).unwrap();
        assert_eq!(states(&watch.updates()), [Protection::Paused]);
        // the hold ends and goes: the baseline stays
        futures_executor::block_on(bus.root_helper().end()).unwrap();
        watch.commands.unbounded_send(Command::Hold(None)).unwrap();
        assert_eq!(states(&watch.updates()), [Protection::Protected]);
        // a hold that did not make the values found changes nothing
        let other = crate::protection::hold_for(
            Values {
                inserted: InsertedDevicePolicy::Reject,
                ..Values::DEFAULT
            },
            Some(1),
            false,
        );
        watch
            .commands
            .unbounded_send(Command::Hold(Some(other)))
            .unwrap();
        assert_eq!(states(&watch.updates()), []);
    }

    #[test]
    fn a_stored_baseline_shows_a_paused_found_at_start_as_paused() {
        let bus = bus(Some(true));
        futures_executor::block_on(
            bus.fake
                .set_parameter(Parameter::ImplicitPolicyTarget(DeviceTarget::Allow)),
        )
        .unwrap();
        let mut pool = LocalPool::new();
        let (_commands, receiver) = unbounded::<Command>();
        let seen = Rc::new(RefCell::new(Vec::new()));
        let (heard, owned) = (Rc::clone(&seen), bus.clone());
        pool.spawner()
            .spawn_local(async move {
                let hold = crate::protection::hold_for(Values::DEFAULT, None, false);
                run_from(&owned, receiver, Some(hold), |u| {
                    heard.borrow_mut().push(u);
                })
                .await;
            })
            .unwrap();
        pool.run_until_stalled();
        assert_eq!(states(&seen.borrow()), [Protection::Paused]);
    }

    #[test]
    fn a_device_blocked_as_it_is_plugged_in_is_reported_once() {
        let mut watch = Watch::new(&bus(None));
        watch.updates();
        let first = keyboard(&watch.bus);
        let blocked: Vec<_> = watch
            .updates()
            .into_iter()
            .filter_map(|u| match u {
                Update::Blocked {
                    device,
                    second_keyboard,
                } => Some((device.handle, second_keyboard)),
                _ => None,
            })
            .collect();
        assert_eq!(blocked, [(first, false)]);
        let second = watch
            .bus
            .fake
            .plug(PluggedDevice::new(0x1234, 0x5678, "Also A Keyboard"));
        let again: Vec<_> = watch
            .updates()
            .into_iter()
            .filter_map(|u| match u {
                Update::Blocked {
                    device,
                    second_keyboard,
                } => Some((device.handle, second_keyboard)),
                _ => None,
            })
            .collect();
        assert_eq!(again, [(second, true)]);
    }

    #[test]
    fn every_device_plugged_in_is_reported_once_with_what_was_decided() {
        let mut watch = Watch::new(&bus(None));
        watch.updates();
        let blocked = keyboard(&watch.bus);
        watch.set(Parameter::ImplicitPolicyTarget(DeviceTarget::Allow));
        watch.updates();
        let allowed = watch
            .bus
            .fake
            .plug(PluggedDevice::new(0x1234, 0x5678, "Allowed"));
        let plugged: Vec<_> = watch
            .updates()
            .into_iter()
            .filter_map(|u| match u {
                Update::Plugged { device } => Some((device.handle, device.target)),
                _ => None,
            })
            .collect();
        assert_eq!(plugged, [(allowed, DeviceTarget::Allow)]);
        assert_ne!(blocked, allowed);
    }

    #[test]
    fn a_blocked_device_is_also_reported_as_plugged_in() {
        let mut watch = Watch::new(&bus(None));
        watch.updates();
        let first = keyboard(&watch.bus);
        let plugged: Vec<_> = watch
            .updates()
            .into_iter()
            .filter_map(|u| match u {
                Update::Plugged { device } => Some((device.handle, device.target)),
                _ => None,
            })
            .collect();
        assert_eq!(plugged, [(first, DeviceTarget::Block)]);
    }

    #[test]
    fn an_allowed_device_is_not_reported() {
        let mut watch = Watch::new(&bus(None));
        watch.updates();
        watch.set(Parameter::ImplicitPolicyTarget(DeviceTarget::Allow));
        watch.updates();
        keyboard(&watch.bus);
        assert!(
            !watch
                .updates()
                .iter()
                .any(|u| matches!(u, Update::Blocked { .. }))
        );
    }
}
