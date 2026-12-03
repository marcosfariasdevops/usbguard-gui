//! Whether the app can reach `usbguard-daemon`, and the loop that keeps that answer true (ADR 0004).
//!
//! [`run`] is the whole connection state machine, with no Qt and no runtime of its own: a future a
//! thread drives, reporting each [`State`] it enters to a callback. It reacts to the bus, not to a
//! timer: when `org.usbguard1` loses its owner the state is [`State::NotRunning`], and when the name
//! returns it connects again and lists the devices again, because device ids change across daemon
//! restarts. A call that hangs while connecting only delays that answer; a newer trigger (the name
//! changing, [`Command::Retry`]) drops the call and starts over. A request in flight, usually one
//! waiting at a password prompt, is dropped only by the name changing, which voids its handles: it
//! is answered [`Error::NotRunning`]. [`Command::Retry`] waits for it instead: the session stays
//! until the request ends, its real outcome is reported, and then the loop connects again.
//!
//! The one thing the bus does not announce is `usbguard-dbus` reaching the daemon behind it: for
//! about a second after the bridge takes the name, every call answers [`Error::NotReady`]. So
//! connecting asks again by itself, after [`RETRY_FIRST`] and then twice as long each time, for
//! [`RETRY_FOR`] in all, before it reports [`State::NotRunning`].
//!
//! Nor does it announce the daemon stopping or restarting under a bridge that keeps running. A
//! listing or a request that ends with [`Error::NotReady`] while connected says so: the session is
//! dropped as for a lost owner ([`State::NotRunning`], the baseline taken again) and the loop
//! connects again the same way. The rule listings of [`Command::Refresh`] are what notices it when
//! nothing else is asked.
//!
//! Once connected the loop keeps the daemon's handle in a session: it follows the daemon's device
//! signals and reports the list again when it changes ([`Update::Devices`]), and runs the
//! [`Command::Act`] requests of the UI through [`perform`], one at a time, reporting each
//! [`Update::Finished`]. A request waits for a password prompt without stopping the signals.
//!
//! The Helper's calls of ADR 0025 ([`Command::Helper`]) take the same slot, so Paused, which waits
//! for the Helper's password prompt, is one request among the others. The loop takes the Helper's
//! hold in ([`Command::Hold`]) to judge the state by the hold's baseline, and finds the devices a
//! Paused let in from the hold's `present` ([`Command::FindLetIn`]).
//!
//! The same loop keeps the policy's rules: the Policy interface has no signals, so it lists them on
//! connecting, on [`Command::Refresh`] (the window gained focus, a timer) and after every request
//! ends, and reports each listing as [`Update::Rules`]. [`Command::Remove`] deletes a rule through
//! the same one-at-a-time slot as a device request.
//!
//! The bus is behind [`Connector`] so the tests drive the loop against a [`FakeDaemon`].
//!
//! [`FakeDaemon`]: crate::daemon::FakeDaemon

use std::collections::HashSet;
use std::future::{Future, pending};
use std::pin::{Pin, pin};
use std::rc::Rc;
use std::time::Duration;

use futures_channel::mpsc::UnboundedReceiver;
use futures_util::StreamExt;
use futures_util::future::{self, Either};
use futures_util::stream;

use crate::daemon::{
    Availability, Daemon, Device, DeviceHandle, DeviceTarget, Error, Event, Events, MatchedRule,
    Parameter, ParameterName, Presence, RuleLine,
};
use crate::devices::{Outcome, Request, apply_event, perform, second_keyboard};
use crate::keeper::{BlockOutcome, LetIn, block_let_in};
use crate::protect::Tightener;
use crate::protection::{self, HelperCall, Hold, Values, baseline_after_restart, values_of};
use crate::rule::{Rule, Target};
use crate::rules_view::{Removal, RemoveOutcome, perform_removal};
use crate::text::{Fault, Message};

/// Where the app stands with the daemon.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// Asking the bus, connecting, listing devices.
    Connecting,
    /// Connected; `devices` is the listing made on connecting, with this run's device handles.
    Connected { devices: Vec<Device> },
    /// The service is not running (`org.usbguard1` has no owner).
    NotRunning,
    /// `usbguard-dbus` is not installed (nothing owns or can activate `org.usbguard1`).
    NotInstalled,
    /// The service answers, but not as `USBGuard` 1.1.2 or newer does; the text says what is missing.
    Incompatible(String),
    /// The daemon answers, but polkit refuses the reads (listing devices or rules): older distro
    /// defaults ask for a password for them, which a read cannot give (ADR 0004). The window can
    /// show nothing until an administrator allows the reads.
    ReadsDenied,
    /// Anything else: no system bus, a refused call. The text is the system's own.
    Error(String),
}

impl State {
    /// The key of [`State::Connected`].
    pub const CONNECTED_KEY: &'static str = "connected";

    /// Whether this is [`State::Connected`].
    #[must_use]
    pub const fn is_connected(&self) -> bool {
        matches!(self, Self::Connected { .. })
    }

    /// A stable name for the QML to switch on: no UI text, see ADR 0006.
    #[must_use]
    pub const fn key(&self) -> &'static str {
        match self {
            Self::Connecting => "connecting",
            Self::Connected { .. } => Self::CONNECTED_KEY,
            Self::NotRunning => "notRunning",
            Self::NotInstalled => "notInstalled",
            Self::Incompatible(_) => "incompatible",
            Self::ReadsDenied => "readsDenied",
            Self::Error(_) => "error",
        }
    }

    /// The catalog's words for what went wrong, for the states that have any; the system's own text is only logged.
    #[must_use]
    pub fn detail(&self) -> String {
        match self {
            Self::Error(_) => Message::explain_fault(Fault::Other),
            _ => String::new(),
        }
    }

    /// As [`Self::from_error`], for the reads a connection makes: a denial there is
    /// [`Self::ReadsDenied`].
    fn from_read_error(error: Error) -> Self {
        match error {
            Error::NotAuthorized => Self::ReadsDenied,
            other => Self::from_error(other),
        }
    }

    fn from_error(error: Error) -> Self {
        match error {
            Error::NotRunning | Error::NotReady => Self::NotRunning,
            Error::Incompatible(why) => Self::Incompatible(why),
            other => Self::Error(other.to_string()),
        }
    }
}

/// What [`run_with`] tells the UI.
#[derive(Clone, Debug, PartialEq)]
pub enum Update {
    /// A state was entered.
    State(State),
    /// Whether the policy the daemon holds has no rules. Sent just before each
    /// `State::Connected`, so the UI never pairs a connected state with a stale answer. The policy
    /// has no signals (ADR 0004): it is read again when the connection is made again
    /// ([`Command::Retry`]).
    Policy { empty: bool },
    /// While connected: the devices now, after the daemon announced a change.
    Devices(Vec<Device>),
    /// A [`Command::Act`] ended.
    Finished { request: Request, outcome: Outcome },
    /// While connected: the policy's rules as the daemon lists them now, or why it could not.
    Rules(Result<Vec<RuleLine>, Error>),
    /// A [`Command::Remove`] ended.
    Removed {
        removal: Removal,
        outcome: RemoveOutcome,
    },
    /// The daemon's parameters now, the baseline they are judged against (the values found when the
    /// daemon was first reached since it started, or the hold's while the daemon keeps the values
    /// the hold made) and whether the helper of ADR 0007 is installed.
    /// Sent with each `State::Connected` and whenever a parameter changes.
    Protection {
        now: Values,
        baseline: Values,
        helper: bool,
    },
    /// A [`Command::Protect`] ended.
    Protected {
        request: protection::Request,
        outcome: protection::Outcome,
    },
    /// A device was plugged in and the daemon decided it, whatever it decided: `device.target` is
    /// the first policy applied to it (#27). Sent before [`Update::Blocked`] or [`Update::LetIn`],
    /// which say more about the same insertion.
    Plugged { device: Device },
    /// A device was plugged in and the daemon blocked or rejected it. `second_keyboard`: it is a
    /// keyboard and another keyboard is connected.
    Blocked {
        device: Device,
        second_keyboard: bool,
    },
    /// A device was plugged in and no rule matched it, so `ImplicitPolicyTarget` allowed it: what
    /// Paused lets in (#13). It is in the list by now.
    LetIn { device: Device },
    /// A [`Command::BlockLetIn`] ended.
    LetInBlocked(BlockOutcome),
    /// The answer to [`Command::FindLetIn`]: the devices connected and allowed whose ids are not
    /// among those it named.
    FoundLetIn(Vec<DeviceHandle>),
}

/// What the UI can ask of [`run`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    /// Connect again and read everything again, whatever the state: now, or as soon as the
    /// request in flight has ended.
    Retry,
    /// Do something to a device. Answered by one [`Update::Finished`], always.
    Act(Request),
    /// List the rules again now. Answered by an [`Update::Rules`] while connected, by nothing otherwise.
    Refresh,
    /// Delete a rule. Answered by one [`Update::Removed`], always.
    Remove(Removal),
    /// Change the protection state. Answered by one [`Update::Protected`], always.
    Protect(protection::Request),
    /// Ask the Helper for `call` (ADR 0025), in the same one-at-a-time slot. Answered by one
    /// [`Update::Protected`] for `request`, always.
    Helper {
        request: protection::Request,
        call: HelperCall,
    },
    /// Which connected, allowed devices are not among these daemon ids (the hold's `present`): what
    /// Paused let in. Answered by one [`Update::FoundLetIn`] while connected, by nothing otherwise.
    FindLetIn(Vec<u32>),
    /// Block, through the helper, the devices Paused let in (#61). Answered by one
    /// [`Update::LetInBlocked`], always.
    BlockLetIn(Vec<DeviceHandle>),
    /// The Helper's hold now (ADR 0025), or none. When the daemon has the values the hold made as
    /// it is first reached (the app started, or `org.usbguard1` got a new owner), only the bridge
    /// restarted or the hold came about before: the hold's baseline is the one the state is judged
    /// by, also when the hold is named after the daemon was reached. Answered by nothing.
    Hold(Option<Hold>),
}

/// The bus, as [`run`] needs it. [`SystemBus`](crate::daemon::SystemBus) is the real one.
pub trait Connector {
    type Daemon: Daemon + 'static;
    type Helper: Tightener + 'static;

    /// Whether the daemon runs, is installed but stopped, or is missing. Must never start it.
    fn availability(&self) -> impl Future<Output = Result<Availability, Error>> + Send;

    /// Connects to a running daemon.
    fn connect(&self) -> impl Future<Output = Result<Self::Daemon, Error>> + Send;

    /// `DaemonStarted` and `DaemonStopped` as the name `org.usbguard1` changes owner. Works while no
    /// daemon runs; other events on the stream are ignored.
    fn owner_events(&self) -> impl Future<Output = Result<Events, Error>> + Send;

    /// How many working input devices outside `USBGuard`'s view (built-in keyboards and touchpads,
    /// Bluetooth input) the lock-out guard may count on; see [`crate::inputs`]. Read from the
    /// system each time it is asked, never from the GUI thread.
    fn other_inputs(&self) -> usize;

    /// The helper of ADR 0007, when it is installed. Never starts it.
    fn helper(&self) -> impl Future<Output = Option<Self::Helper>> + Send;

    /// Waits for `time`: between two goes at a bridge that is not ready yet.
    fn sleep(&self, time: Duration) -> impl Future<Output = ()> + Send;
}

/// The wait after the first go at a bridge that is not connected to the daemon yet (upstream
/// connects one second after it takes the name). Each wait after it is twice as long, up to
/// [`RETRY_LONGEST`].
pub const RETRY_FIRST: Duration = Duration::from_millis(500);
/// The longest single wait.
pub const RETRY_LONGEST: Duration = Duration::from_secs(4);
/// Once the waits add up to this, a bridge that is still not ready is reported as not running.
pub const RETRY_FOR: Duration = Duration::from_secs(30);

enum Trigger {
    Retry,
    Started,
    Stopped,
    /// The bridge answered that it has no daemon behind it (#115): the daemon went away under it,
    /// and the name did not change owner.
    Lost,
}

/// What the one-at-a-time slot can hold.
#[derive(Clone)]
enum Job {
    Device(Request),
    Remove(Removal),
    Protect(protection::Request),
    Helper(protection::Request, HelperCall),
    BlockLetIn(Vec<DeviceHandle>),
}

enum Done {
    Device(Outcome),
    Remove(RemoveOutcome),
    Protect(protection::Outcome),
    BlockLetIn(Vec<(DeviceHandle, LetIn)>),
}

impl Done {
    /// Whether the request ended on a bridge with no daemon behind it.
    fn lost(&self) -> bool {
        match self {
            Self::Device(Outcome::Failed { error, .. })
            | Self::Remove(RemoveOutcome::Failed(error))
            | Self::Protect(protection::Outcome::Failed(error)) => *error == Error::NotReady,
            Self::BlockLetIn(results) => results
                .iter()
                .any(|(_, result)| *result == LetIn::Failed(Error::NotReady)),
            _ => false,
        }
    }
}

/// A running request.
struct Acting {
    job: Job,
    future: Pin<Box<dyn Future<Output = Done>>>,
}

type Listing = Pin<Box<dyn Future<Output = Result<Vec<RuleLine>, Error>>>>;

/// What the loop holds while connected.
struct Session<D: Daemon, H: Tightener> {
    daemon: Rc<D>,
    helper: Option<Rc<H>>,
    events: Events,
    devices: Vec<Device>,
    policy_empty: bool,
    values: Values,
    baseline: Values,
    /// Devices plugged in whose policy the daemon has not applied yet.
    fresh: HashSet<DeviceHandle>,
    acting: Option<Acting>,
    /// A listing of the rules in flight, and whether another is wanted when it ends.
    listing: Option<Listing>,
    relist: bool,
}

enum Step {
    Event(Event),
    Done(Done),
    Listed(Result<Vec<RuleLine>, Error>),
}

impl<D: Daemon + 'static, H: Tightener + 'static> Session<D, H> {
    fn start(&mut self, job: Job, other_inputs: usize) {
        let daemon = Rc::clone(&self.daemon);
        let helper = self.helper.clone();
        let devices = self.devices.clone();
        let (heard, baseline) = (self.values, self.baseline);
        let asked = job.clone();
        self.acting = Some(Acting {
            job,
            future: Box::pin(async move {
                match asked {
                    Job::Device(request) => {
                        Done::Device(perform(&*daemon, &devices, &request, other_inputs).await)
                    }
                    Job::Remove(removal) => Done::Remove(
                        perform_removal(&*daemon, &devices, &removal, other_inputs).await,
                    ),
                    // The values the signals brought so far can be behind the daemon (a request
                    // that just ended, a change made elsewhere), and the steps and the choice of
                    // helper or prompt are made from them: read them now (#117).
                    Job::Protect(request) => {
                        Done::Protect(match values_now(&*daemon, heard).await {
                            Ok(now) => {
                                protection::perform(
                                    &*daemon,
                                    helper.as_deref(),
                                    &devices,
                                    now,
                                    baseline,
                                    &request,
                                    other_inputs,
                                )
                                .await
                            }
                            Err(error) => protection::Outcome::Failed(error),
                        })
                    }
                    Job::Helper(request, call) => {
                        Done::Protect(match values_now(&*daemon, heard).await {
                            Ok(now) => {
                                protection::through_helper(
                                    &*daemon,
                                    helper.as_deref(),
                                    (now, baseline),
                                    &request,
                                    call,
                                )
                                .await
                            }
                            Err(error) => protection::Outcome::Failed(error),
                        })
                    }
                    Job::BlockLetIn(handles) => Done::BlockLetIn(
                        block_let_in(helper.as_deref(), &devices, &handles, other_inputs).await,
                    ),
                }
            }),
        });
    }

    /// Lists the rules, after the listing in flight if there is one: it may have been made before
    /// the change that asks for this one.
    fn list(&mut self) {
        if self.listing.is_some() {
            self.relist = true;
        } else {
            let daemon = Rc::clone(&self.daemon);
            self.listing = Some(Box::pin(async move { daemon.list_rule_lines(None).await }));
        }
    }

    /// The next signal, or the end of the running request, whichever comes first.
    async fn step(&mut self) -> Step {
        loop {
            let Self {
                events,
                acting,
                listing,
                ..
            } = self;
            let done = async {
                match acting {
                    Some(acting) => acting.future.as_mut().await,
                    None => pending().await,
                }
            };
            let listed = async {
                match listing {
                    Some(listing) => listing.as_mut().await,
                    None => pending().await,
                }
            };
            match future::select(
                pin!(future::select(pin!(done), pin!(listed))),
                events.next(),
            )
            .await
            {
                Either::Left((Either::Left((outcome, _)), _)) => return Step::Done(outcome),
                Either::Left((Either::Right((rules, _)), _)) => return Step::Listed(rules),
                Either::Right((Some(event), _)) => return Step::Event(event),
                // the stream ended: the owner events notice the daemon going, so just stop listening
                Either::Right((None, _)) => *events = Box::pin(stream::pending()),
            }
        }
    }
}

enum Wake {
    Trigger(Trigger),
    Act(Job),
    Refresh,
    Hold(Option<Hold>),
    FindLetIn(Vec<u32>),
    Session(Step),
}

/// Runs until `commands` is dropped. Every state entered goes to `report`, in order.
pub async fn run<C: Connector>(
    connector: &C,
    commands: UnboundedReceiver<Command>,
    mut report: impl FnMut(State),
) {
    run_with(connector, commands, |update| {
        if let Update::State(state) = update {
            report(state);
        }
    })
    .await;
}

/// [`run`] with everything it knows: the device list while connected and the end of each request.
pub async fn run_with<C: Connector>(
    connector: &C,
    commands: UnboundedReceiver<Command>,
    report: impl FnMut(Update),
) {
    run_from(connector, commands, None, report).await;
}

/// [`run_with`] with the Helper's `hold` known from the start: the state is judged against the
/// values the hold goes back to instead of the values found on connecting, so a Paused or Locked
/// the Helper holds is seen as such. When the daemon restarts, the baseline is taken again
/// ([`baseline_after_restart`]) against the hold [`Command::Hold`] last named.
pub async fn run_from<C: Connector>(
    connector: &C,
    mut commands: UnboundedReceiver<Command>,
    mut hold: Option<Hold>,
    mut report: impl FnMut(Update),
) {
    let mut baseline = hold.as_ref().and_then(values_of);
    let mut found = None;
    loop {
        match connector.owner_events().await {
            Ok(mut owner) => {
                if watch(
                    connector,
                    &mut owner,
                    &mut commands,
                    &mut Known {
                        baseline: &mut baseline,
                        found: &mut found,
                        hold: &mut hold,
                    },
                    &mut report,
                )
                .await
                {
                    return;
                }
                report(Update::State(State::Error(
                    "the bus connection closed".to_owned(),
                )));
            }
            Err(error) => report(Update::State(State::from_error(error))),
        }
        // Nothing to listen to: only the user can make it worth trying again.
        loop {
            match commands.next().await {
                None => return,
                Some(Command::Retry) => break,
                Some(Command::Act(request)) => not_connected(&mut report, Job::Device(request)),
                Some(Command::Remove(removal)) => not_connected(&mut report, Job::Remove(removal)),
                Some(Command::Protect(request)) => {
                    not_connected(&mut report, Job::Protect(request));
                }
                Some(Command::Helper { request, call }) => {
                    not_connected(&mut report, Job::Helper(request, call));
                }
                Some(Command::BlockLetIn(handles)) => {
                    not_connected(&mut report, Job::BlockLetIn(handles));
                }
                Some(Command::Refresh | Command::FindLetIn(_)) => {}
                Some(Command::Hold(kept)) => hold = kept,
            }
        }
    }
}

fn not_connected(report: &mut impl FnMut(Update), job: Job) {
    report(match job {
        Job::Device(request) => Update::Finished {
            request,
            outcome: Outcome::Failed {
                error: Error::NotRunning,
                policy_changed: false,
            },
        },
        Job::Remove(removal) => Update::Removed {
            removal,
            outcome: RemoveOutcome::Failed(Error::NotRunning),
        },
        Job::Protect(request) | Job::Helper(request, _) => Update::Protected {
            request,
            outcome: protection::Outcome::Failed(Error::NotRunning),
        },
        Job::BlockLetIn(handles) => Update::LetInBlocked(BlockOutcome::Done(
            handles
                .into_iter()
                .map(|handle| (handle, LetIn::Failed(Error::NotRunning)))
                .collect(),
        )),
    });
}

/// What the loop keeps across connections: the baseline, once taken, the values found when it
/// was taken from them, and the Helper's hold.
struct Known<'a> {
    baseline: &'a mut Option<Values>,
    found: &'a mut Option<Values>,
    hold: &'a mut Option<Hold>,
}

impl Known<'_> {
    /// Takes in the Helper's hold. A hold whose values are the ones found when the baseline was
    /// taken made them: its baseline is the one, and `session` is judged by it from now on.
    fn hold<D: Daemon, H: Tightener>(
        &mut self,
        hold: Option<Hold>,
        session: Option<&mut Session<D, H>>,
        report: &mut impl FnMut(Update),
    ) {
        *self.hold = hold;
        let Some(found) = *self.found else {
            return;
        };
        let baseline = baseline_after_restart(self.hold.as_ref(), found);
        if baseline == found || *self.baseline == Some(baseline) {
            return;
        }
        *self.baseline = Some(baseline);
        if let Some(session) = session {
            session.baseline = baseline;
            report(protection_update(session));
        }
    }
}

/// The loop proper. `true` when the commands ended, `false` when the bus stream did.
async fn watch<C: Connector>(
    connector: &C,
    owner: &mut Events,
    commands: &mut UnboundedReceiver<Command>,
    known: &mut Known<'_>,
    report: &mut impl FnMut(Update),
) -> bool {
    let mut pending = Some(Trigger::Retry);
    let mut session: Option<Session<C::Daemon, C::Helper>> = None;
    // a Retry that arrived during a request, kept for when the request ends
    let mut retry_wanted = false;
    loop {
        let trigger = match pending.take() {
            Some(trigger) => trigger,
            None => match next(owner, commands, session.as_mut()).await {
                // The daemon is there and the call cannot be taken back: dropping the session
                // would call the request failed while its prompt is still open (#118).
                Ok(Wake::Trigger(Trigger::Retry))
                    if session.as_ref().is_some_and(|s| s.acting.is_some()) =>
                {
                    retry_wanted = true;
                    continue;
                }
                Ok(Wake::Trigger(trigger)) => trigger,
                Ok(Wake::Act(job)) => {
                    act(session.as_mut(), job, connector.other_inputs(), report);
                    continue;
                }
                Ok(Wake::Refresh) => {
                    if let Some(session) = session.as_mut() {
                        session.list();
                    }
                    continue;
                }
                Ok(Wake::Hold(hold)) => {
                    known.hold(hold, session.as_mut(), report);
                    continue;
                }
                Ok(Wake::FindLetIn(present)) => {
                    if let Some(session) = session.as_ref() {
                        report(Update::FoundLetIn(not_present(&session.devices, &present)));
                    }
                    continue;
                }
                Ok(Wake::Session(step)) => {
                    if let Some(session) = session.as_mut() {
                        if advance(session, step, report) == Reach::Lost {
                            pending = Some(Trigger::Lost);
                        } else if retry_wanted && session.acting.is_none() {
                            pending = Some(Trigger::Retry);
                        }
                    }
                    continue;
                }
                Err(commands_ended) => return commands_ended,
            },
        };
        retry_wanted = false;
        // the daemon's handles are void from here on, and so is a request in flight
        if let Some(acting) = session.take().and_then(|s| s.acting) {
            not_connected(report, acting.job);
        }
        // a new owner of org.usbguard1, or a daemon that went away under it: the baseline is taken
        // again from the values found then
        if !matches!(trigger, Trigger::Retry) {
            *known.baseline = None;
            *known.found = None;
        }
        match trigger {
            Trigger::Stopped => report(Update::State(State::NotRunning)),
            Trigger::Started | Trigger::Retry | Trigger::Lost => {
                if matches!(trigger, Trigger::Lost) {
                    // what the session showed is the old daemon's
                    report(Update::State(State::NotRunning));
                }
                report(Update::State(State::Connecting));
                match connecting(connector, owner, commands, known, report).await {
                    Ok((connected, again)) => {
                        session = connected;
                        pending = again;
                    }
                    Err(commands_ended) => return commands_ended,
                }
            }
        }
    }
}

/// Connects to the daemon while still taking commands. The session when it connected, or the trigger
/// that interrupted the attempt; `Err` when the commands or the bus stream ended.
async fn connecting<C: Connector>(
    connector: &C,
    owner: &mut Events,
    commands: &mut UnboundedReceiver<Command>,
    known: &mut Known<'_>,
    report: &mut impl FnMut(Update),
) -> Result<(Option<Session<C::Daemon, C::Helper>>, Option<Trigger>), bool> {
    let mut attempt = pin!(connect(connector));
    loop {
        match future::select(
            attempt.as_mut(),
            pin!(next::<C::Daemon, C::Helper>(owner, commands, None)),
        )
        .await
        {
            Either::Left((Ok(mut connected), _)) => {
                if known.baseline.is_none() {
                    *known.found = Some(connected.values);
                }
                connected.baseline = *known.baseline.get_or_insert_with(|| {
                    baseline_after_restart(known.hold.as_ref(), connected.values)
                });
                report(protection_update(&connected));
                report(Update::Policy {
                    empty: connected.policy_empty,
                });
                report(Update::State(State::Connected {
                    devices: connected.devices.clone(),
                }));
                return Ok((Some(connected), None));
            }
            Either::Left((Err(state), _)) => {
                report(Update::State(state));
                return Ok((None, None));
            }
            Either::Right((Ok(Wake::Trigger(trigger)), _)) => return Ok((None, Some(trigger))),
            Either::Right((Ok(Wake::Act(job)), _)) => not_connected(report, job),
            Either::Right((Ok(Wake::Hold(hold)), _)) => {
                known.hold(hold, None::<&mut Session<C::Daemon, C::Helper>>, report);
            }
            Either::Right((Ok(Wake::Refresh | Wake::FindLetIn(_) | Wake::Session(_)), _)) => {}
            Either::Right((Err(commands_ended), _)) => return Err(commands_ended),
        }
    }
}

fn protection_update<D: Daemon, H: Tightener>(session: &Session<D, H>) -> Update {
    Update::Protection {
        now: session.values,
        baseline: session.baseline,
        helper: session.helper.is_some(),
    }
}

fn act<D: Daemon + 'static, H: Tightener + 'static>(
    session: Option<&mut Session<D, H>>,
    job: Job,
    other_inputs: usize,
    report: &mut impl FnMut(Update),
) {
    match session {
        None => not_connected(report, job),
        Some(session) if session.acting.is_some() => report(match job {
            Job::Device(request) => Update::Finished {
                request,
                outcome: Outcome::Busy,
            },
            Job::Remove(removal) => Update::Removed {
                removal,
                outcome: RemoveOutcome::Busy,
            },
            Job::Protect(request) | Job::Helper(request, _) => Update::Protected {
                request,
                outcome: protection::Outcome::Busy,
            },
            Job::BlockLetIn(_) => Update::LetInBlocked(BlockOutcome::Busy),
        }),
        Some(session) => session.start(job, other_inputs),
    }
}

/// Whether the session still reaches the daemon.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Reach {
    Kept,
    /// The bridge has no daemon behind it: the handles, the values and the signals since are the
    /// old daemon's, and the session has to go.
    Lost,
}

fn advance<D: Daemon + 'static, H: Tightener + 'static>(
    session: &mut Session<D, H>,
    step: Step,
    report: &mut impl FnMut(Update),
) -> Reach {
    match step {
        Step::Event(event) => {
            let first = first_policy(&mut session.fresh, &event);
            if apply_event(&mut session.devices, &event) {
                report(Update::Devices(session.devices.clone()));
            }
            if let Some(first) = first {
                let handle = first.handle();
                if let Some(device) = session.devices.iter().find(|d| d.handle == handle) {
                    report(Update::Plugged {
                        device: device.clone(),
                    });
                    match first {
                        First::Blocked(_) => report(Update::Blocked {
                            device: device.clone(),
                            second_keyboard: second_keyboard(&session.devices, handle),
                        }),
                        First::LetIn(_) => report(Update::LetIn {
                            device: device.clone(),
                        }),
                        First::Allowed(_) => {}
                    }
                }
            }
            if let Event::ParameterChanged { name, new, .. } = &event
                && let Some(value) =
                    ParameterName::from_name(name).and_then(|name| Parameter::parse(name, new))
            {
                session.values = session.values.with(value);
                report(protection_update(session));
            }
        }
        Step::Done(done) => {
            let lost = done.lost();
            if let Some(acting) = session.acting.take() {
                match (acting.job, done) {
                    (Job::Device(request), Done::Device(outcome)) => {
                        report(Update::Finished { request, outcome });
                    }
                    (Job::Remove(removal), Done::Remove(outcome)) => {
                        report(Update::Removed { removal, outcome });
                    }
                    (Job::Protect(request) | Job::Helper(request, _), Done::Protect(outcome)) => {
                        report(Update::Protected { request, outcome });
                    }
                    (Job::BlockLetIn(_), Done::BlockLetIn(results)) => {
                        report(Update::LetInBlocked(BlockOutcome::Done(results)));
                    }
                    // a job makes its own kind of result
                    _ => {}
                }
                // the request may have changed the policy, and the daemon does not say
                session.list();
            }
            if lost {
                return Reach::Lost;
            }
        }
        Step::Listed(rules) => {
            session.listing = None;
            if rules == Err(Error::NotReady) {
                return Reach::Lost;
            }
            report(Update::Rules(rules));
            if std::mem::take(&mut session.relist) {
                session.list();
            }
        }
    }
    Reach::Kept
}

/// What the first policy the daemon applied to a freshly plugged-in device decided.
enum First {
    /// It was blocked or rejected.
    Blocked(DeviceHandle),
    /// It was allowed although no rule matched: the implicit target let it in.
    LetIn(DeviceHandle),
    /// A rule allowed it.
    Allowed(DeviceHandle),
}

impl First {
    const fn handle(&self) -> DeviceHandle {
        match self {
            Self::Blocked(handle) | Self::LetIn(handle) | Self::Allowed(handle) => *handle,
        }
    }
}

/// Follows a device from its insertion to the first policy the daemon applies to it, which is the
/// one the insertion decided.
fn first_policy(fresh: &mut HashSet<DeviceHandle>, event: &Event) -> Option<First> {
    match event {
        Event::DevicePresenceChanged {
            device,
            presence: Presence::Insert,
            ..
        } => {
            fresh.insert(*device);
            None
        }
        Event::DevicePresenceChanged {
            device,
            presence: Presence::Remove,
            ..
        } => {
            fresh.remove(device);
            None
        }
        Event::DevicePolicyApplied {
            device,
            target,
            matched,
            ..
        } => {
            if !fresh.remove(device) {
                None
            } else if *target != DeviceTarget::Allow {
                Some(First::Blocked(*device))
            } else {
                Some(if *matched == MatchedRule::Implicit {
                    First::LetIn(*device)
                } else {
                    First::Allowed(*device)
                })
            }
        }
        _ => None,
    }
}

/// The next thing to react to; `Err(true)` when the commands ended, `Err(false)` when the bus did.
async fn next<D: Daemon + 'static, H: Tightener + 'static>(
    owner: &mut Events,
    commands: &mut UnboundedReceiver<Command>,
    mut session: Option<&mut Session<D, H>>,
) -> Result<Wake, bool> {
    let bus = async {
        loop {
            match future::select(owner.next(), commands.next()).await {
                Either::Left((Some(Event::DaemonStarted), _)) => {
                    return Ok(Wake::Trigger(Trigger::Started));
                }
                Either::Left((Some(Event::DaemonStopped), _)) => {
                    return Ok(Wake::Trigger(Trigger::Stopped));
                }
                Either::Left((Some(_), _)) => {}
                Either::Left((None, _)) => return Err(false),
                Either::Right((Some(Command::Retry), _)) => {
                    return Ok(Wake::Trigger(Trigger::Retry));
                }
                Either::Right((Some(Command::Act(request)), _)) => {
                    return Ok(Wake::Act(Job::Device(request)));
                }
                Either::Right((Some(Command::Remove(removal)), _)) => {
                    return Ok(Wake::Act(Job::Remove(removal)));
                }
                Either::Right((Some(Command::Protect(request)), _)) => {
                    return Ok(Wake::Act(Job::Protect(request)));
                }
                Either::Right((Some(Command::Helper { request, call }), _)) => {
                    return Ok(Wake::Act(Job::Helper(request, call)));
                }
                Either::Right((Some(Command::BlockLetIn(handles)), _)) => {
                    return Ok(Wake::Act(Job::BlockLetIn(handles)));
                }
                Either::Right((Some(Command::FindLetIn(present)), _)) => {
                    return Ok(Wake::FindLetIn(present));
                }
                Either::Right((Some(Command::Refresh), _)) => return Ok(Wake::Refresh),
                Either::Right((Some(Command::Hold(hold)), _)) => return Ok(Wake::Hold(hold)),
                Either::Right((None, _)) => return Err(true),
            }
        }
    };
    let signals = async {
        match session.as_mut() {
            Some(session) => session.step().await,
            None => pending().await,
        }
    };
    match future::select(pin!(bus), pin!(signals)).await {
        Either::Left((wake, _)) => wake,
        Either::Right((step, _)) => Ok(Wake::Session(step)),
    }
}

/// Why a go at connecting did not connect.
enum Refusal {
    /// The bridge owns the name and is not connected to the daemon: worth another go soon.
    NotReady,
    /// The state to report.
    State(State),
}

impl Refusal {
    fn of(error: Error, state: impl FnOnce(Error) -> State) -> Self {
        match error {
            Error::NotReady => Self::NotReady,
            other => Self::State(state(other)),
        }
    }

    fn call(error: Error) -> Self {
        Self::of(error, State::from_error)
    }

    fn read(error: Error) -> Self {
        Self::of(error, State::from_read_error)
    }
}

/// Connects, asking again for a while as long as the bridge is not ready (#114): nothing on the
/// bus says when it is, and a service that is up must not wait for the user to press Retry.
async fn connect<C: Connector>(connector: &C) -> Result<Session<C::Daemon, C::Helper>, State> {
    let (mut wait, mut waited) = (RETRY_FIRST, Duration::ZERO);
    loop {
        match attempt(connector).await {
            Ok(session) => return Ok(session),
            Err(Refusal::State(state)) => return Err(state),
            Err(Refusal::NotReady) if waited >= RETRY_FOR => return Err(State::NotRunning),
            Err(Refusal::NotReady) => {
                connector.sleep(wait).await;
                waited += wait;
                wait = (wait * 2).min(RETRY_LONGEST);
            }
        }
    }
}

/// One go at connecting: ask the bus, connect, follow the signals, list the devices.
async fn attempt<C: Connector>(connector: &C) -> Result<Session<C::Daemon, C::Helper>, Refusal> {
    let state = |state| Err(Refusal::State(state));
    match connector.availability().await {
        Ok(Availability::Running) => {}
        Ok(Availability::Stopped) => return state(State::NotRunning),
        Ok(Availability::NotInstalled) => return state(State::NotInstalled),
        Err(error) => return state(State::from_error(error)),
    }
    let daemon = connector.connect().await.map_err(Refusal::call)?;
    // listening first, so a device that appears during the listing is not missed
    let events = daemon.events().await.map_err(Refusal::call)?;
    let devices = daemon
        .list_devices(&Rule::new(Target::Match))
        .await
        .map_err(Refusal::read)?;
    // as lines: a rule this app cannot read is still a rule of the policy (#128)
    let policy_empty = daemon
        .list_rule_lines(None)
        .await
        .map_err(Refusal::read)?
        .is_empty();
    let values = read_values(&daemon).await.map_err(Refusal::read)?;
    let helper = connector.helper().await.map(Rc::new);
    let mut session = Session {
        daemon: Rc::new(daemon),
        helper,
        events,
        devices,
        policy_empty,
        values,
        baseline: values,
        fresh: HashSet::new(),
        acting: None,
        listing: None,
        relist: false,
    };
    session.list();
    Ok(session)
}

/// The devices of `devices` that are allowed and whose ids are not in `present`.
fn not_present(devices: &[Device], present: &[u32]) -> Vec<DeviceHandle> {
    devices
        .iter()
        .filter(|d| d.target == DeviceTarget::Allow && !present.contains(&d.handle.0))
        .map(|d| d.handle)
        .collect()
}

/// The daemon's values as just read; where polkit refuses the read (an inactive session, by
/// default) the last values heard are all there is, and the helper may still be allowed there.
async fn values_now<D: Daemon>(daemon: &D, heard: Values) -> Result<Values, Error> {
    read_values(daemon).await.or_else(|error| match error {
        Error::NotAuthorized => Ok(heard),
        other => Err(other),
    })
}

pub(crate) async fn read_values<D: Daemon>(daemon: &D) -> Result<Values, Error> {
    let wrong = |what: &str| Error::Incompatible(format!("{what} read as another parameter"));
    let Parameter::InsertedDevicePolicy(inserted) = daemon
        .get_parameter(ParameterName::InsertedDevicePolicy)
        .await?
    else {
        return Err(wrong("InsertedDevicePolicy"));
    };
    let Parameter::ImplicitPolicyTarget(implicit) = daemon
        .get_parameter(ParameterName::ImplicitPolicyTarget)
        .await?
    else {
        return Err(wrong("ImplicitPolicyTarget"));
    };
    Ok(Values { inserted, implicit })
}

#[cfg(any(test, feature = "fake"))]
pub mod fake;
#[cfg(test)]
mod tests;
