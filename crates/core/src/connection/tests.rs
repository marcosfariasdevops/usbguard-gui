//! The connection loop against a [`FakeDaemon`] behind a bus that can lose the daemon, the service
//! and itself.

use std::cell::RefCell;
use std::future::{Future, pending, ready};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use futures_channel::mpsc::{UnboundedSender, unbounded};
use futures_executor::LocalPool;
use futures_util::task::LocalSpawnExt;

use super::*;
use crate::daemon::{DeviceHandle, FakeDaemon, PluggedDevice};

#[derive(PartialEq)]
enum Fault {
    None,
    /// There is no system bus to connect to.
    BusDown,
    /// Asking the bus whether the service runs never gets an answer.
    Hangs,
}

struct Bus {
    installed: bool,
    running: bool,
    fault: Fault,
    incompatible: Option<String>,
    other_inputs: usize,
    subscribers: Vec<UnboundedSender<Event>>,
}

/// A system bus with one `org.usbguard1` that comes and goes.
#[derive(Clone)]
struct TestBus {
    fake: FakeDaemon,
    bus: Arc<Mutex<Bus>>,
}

impl TestBus {
    fn new(installed: bool, running: bool) -> Self {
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
                subscribers: Vec::new(),
            })),
        }
    }

    fn bus(&self) -> std::sync::MutexGuard<'_, Bus> {
        self.bus.lock().unwrap()
    }

    fn announce(&self, event: &Event) {
        for subscriber in &self.bus().subscribers {
            subscriber.unbounded_send(event.clone()).unwrap();
        }
    }

    fn stop(&self) {
        self.fake.stop();
        self.bus().running = false;
        self.announce(&Event::DaemonStopped);
    }

    fn start(&self) {
        self.fake.start();
        let mut bus = self.bus();
        bus.installed = true;
        bus.running = true;
        drop(bus);
        self.announce(&Event::DaemonStarted);
    }
}

impl Connector for TestBus {
    type Daemon = FakeDaemon;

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

    struct Watch {
        pool: LocalPool,
        bus: TestBus,
        commands: UnboundedSender<Command>,
        updates: Rc<RefCell<Vec<Update>>>,
    }

    impl Watch {
        fn new(bus: &TestBus) -> Self {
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

        fn updates(&mut self) -> Vec<Update> {
            self.pool.run_until_stalled();
            std::mem::take(&mut *self.updates.borrow_mut())
        }

        fn send(&self, command: Command) {
            self.commands.unbounded_send(command).unwrap();
        }
    }

    fn listings(updates: &[Update]) -> Vec<Result<Vec<RuleLine>, Error>> {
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
