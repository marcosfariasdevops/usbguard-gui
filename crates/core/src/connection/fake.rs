//! A system bus for tests: one `org.usbguard1` in front of a [`FakeDaemon`] that comes and goes,
//! and the Helper of ADR 0007 and ADR 0025 in front of the same daemon, keeping its hold as the
//! real one does ([`FakeHelper`], [`Held`]). Nothing here touches the real bus; the connection
//! loop's tests and the session's run against it.

use std::future::{Future, pending, ready};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use futures_channel::mpsc::{UnboundedSender, unbounded};

use super::{Connector, read_values};
use crate::daemon::DeviceTarget;
use crate::daemon::{
    Availability, Daemon, Error, Event, Events, FakeDaemon, InsertedDevicePolicy, Parameter,
    ParameterName,
};
use crate::protection::{Hold, values_of};

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // why: nothing panics while holding the lock, so it is never poisoned; if it were, the data is still plain
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn not_made() -> Error {
    Error::Other("a hold the fake did not make".to_owned())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    None,
    /// There is no system bus to connect to.
    BusDown,
    /// Asking the bus whether the service runs never gets an answer.
    Hangs,
}

/// What the fake bus knows and can be told to do wrong.
pub struct Bus {
    pub installed: bool,
    pub running: bool,
    pub fault: Fault,
    /// What a service that answers, but not as `USBGuard` does, is missing.
    pub incompatible: Option<String>,
    pub other_inputs: usize,
    /// The helper of ADR 0007: `None` when it is not installed, else whether polkit allows the caller.
    pub helper: Option<bool>,
    /// Every wait the loop asked for. None takes any time, unless `sleep_parks`.
    pub slept: Vec<Duration>,
    /// A wait lasts until [`FakeBus::wake`], or until something else wakes the loop.
    pub sleep_parks: bool,
    sleepers: Vec<futures_channel::oneshot::Sender<()>>,
    subscribers: Vec<UnboundedSender<Event>>,
}

/// A system bus with one `org.usbguard1` that comes and goes.
#[derive(Clone)]
pub struct FakeBus {
    pub fake: FakeDaemon,
    bus: Arc<Mutex<Bus>>,
    /// What the Helper keeps; it can keep a deadline.
    pub held: Arc<Mutex<Held>>,
}

impl FakeBus {
    /// A bus whose service is `installed` and `running`, with no helper and no hold.
    #[must_use]
    pub fn new(installed: bool, running: bool) -> Self {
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

    /// This bus in front of `fake` instead: a daemon made with its builder methods.
    #[must_use]
    pub fn with_fake(self, fake: FakeDaemon) -> Self {
        Self { fake, ..self }
    }

    /// The Helper as root sees it, as its timer reaches it.
    #[must_use]
    pub fn root_helper(&self) -> FakeHelper {
        FakeHelper {
            fake: self.fake.clone(),
            allowed: true,
            held: Arc::clone(&self.held),
        }
    }

    /// What the bus knows, to read or change.
    pub fn bus(&self) -> MutexGuard<'_, Bus> {
        lock(&self.bus)
    }

    fn announce(&self, event: &Event) {
        for subscriber in &self.bus().subscribers {
            // a subscriber that is gone has stopped listening
            subscriber.unbounded_send(event.clone()).ok();
        }
    }

    /// The service stops: the daemon goes and `org.usbguard1` loses its owner.
    pub fn stop(&self) {
        self.fake.stop();
        self.bus().running = false;
        self.announce(&Event::DaemonStopped);
    }

    /// Ends the waits of [`Bus::sleep_parks`].
    pub fn wake(&self) {
        for sleeper in self.bus().sleepers.drain(..) {
            let _ = sleeper.send(());
        }
    }

    /// The service starts: the daemon is back and `org.usbguard1` has an owner again.
    pub fn start(&self) {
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
pub struct Held {
    pub state: crate::protect::HelperState,
    pub now: u64,
}

impl Held {
    /// A running Paused is over: the hold notes when, as the Helper's does.
    fn ended(&mut self) {
        let now = self.now;
        if let Some(hold) = self.state.hold.as_mut().filter(|h| h.paused()) {
            hold.paused_until = None;
            hold.logout_session = None;
            hold.ended = Some(now);
            hold.end_failed = false;
        }
    }

    /// Forgets an ended hold, as `Settle` does.
    pub fn settle(&mut self) {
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
pub struct FakeHelper {
    pub fake: FakeDaemon,
    pub allowed: bool,
    pub held: Arc<Mutex<Held>>,
}

impl FakeHelper {
    fn held(&self) -> std::sync::MutexGuard<'_, Held> {
        lock(&self.held)
    }

    /// Ends a running Paused as the Helper does: back to the baseline, the hold ended.
    ///
    /// # Errors
    /// The daemon's, when the baseline cannot be set.
    pub async fn end(&self) -> Result<(), Error> {
        let hold = self.held().state.hold.clone();
        let Some(hold) = hold.filter(Hold::paused) else {
            return Ok(());
        };
        let baseline = values_of(&hold).ok_or_else(not_made)?;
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
            return Err(Error::Other("not ImplicitPolicyTarget".to_owned()));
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
            return Err(Error::Other("not ImplicitPolicyTarget".to_owned()));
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
        let logout = minutes == crate::protection::PAUSE_UNTIL_LOGOUT;
        if !logout && !crate::protection::PAUSE_CHOICES.contains(&minutes) {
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
        hold.paused_until = (!logout).then_some(until);
        hold.logout_session = logout.then(|| "test-session".to_owned());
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
        let baseline = values_of(&hold).ok_or_else(not_made)?;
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

/// The Helper's `ApplyRules` and `ApplyPreset` (ADR 0015, ADR 0020) on the fake daemon: the checks
/// and the writes of the real one, with polkit's answer `allowed` and no prompt; `ApplyPreset`
/// makes the preset the active one (ADR 0025).
impl crate::apply::Helper for FakeHelper {
    async fn apply_rules(
        &self,
        _label: &str,
        expected: &[crate::rule::Rule],
        target: &[crate::rule::Rule],
        options: crate::apply::Options,
    ) -> Result<crate::apply::Outcome, crate::apply::ApplyError> {
        self.check()
            .map_err(|cause| crate::apply::ApplyError::Daemon {
                cause,
                left: crate::apply::Left::Unchanged,
                prompts: 0,
            })?;
        let request = crate::apply::Request {
            expected: expected.to_vec(),
            target: target.to_vec(),
            options,
        };
        let plan = crate::apply::check(&self.fake, &request).await?;
        if plan.is_empty() {
            return Ok(crate::apply::Outcome::default());
        }
        crate::apply::write(&self.fake, &plan).await
    }

    async fn apply_preset(
        &self,
        id: &str,
        expected: &[crate::rule::Rule],
        target: &[crate::rule::Rule],
        options: crate::apply::Options,
    ) -> Result<crate::apply::Outcome, crate::apply::ApplyError> {
        let outcome = self.apply_rules(id, expected, target, options).await?;
        self.held().state.active_preset = Some(id.to_owned());
        Ok(outcome)
    }
}

impl Connector for FakeBus {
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
