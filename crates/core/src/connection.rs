//! Whether the app can reach `usbguard-daemon`, and the loop that keeps that answer true (ADR 0004).
//!
//! [`run`] is the whole connection state machine, with no Qt and no runtime of its own: a future a
//! thread drives, reporting each [`State`] it enters to a callback. It reacts to the bus, not to a
//! timer: when `org.usbguard1` loses its owner the state is [`State::NotRunning`], and when the name
//! returns it connects again and lists the devices again, because device ids change across daemon
//! restarts. A call that hangs only delays the answer to that call; a newer trigger (the name
//! changing, [`Command::Retry`]) drops the call and starts over.
//!
//! Once connected the loop keeps the daemon's handle in a session: it follows the daemon's device
//! signals and reports the list again when it changes ([`Update::Devices`]), and runs the
//! [`Command::Act`] requests of the UI through [`perform`], one at a time, reporting each
//! [`Update::Finished`]. A request waits for a password prompt without stopping the signals.
//!
//! The bus is behind [`Connector`] so the tests drive the loop against a [`FakeDaemon`].
//!
//! [`FakeDaemon`]: crate::daemon::FakeDaemon

use std::future::{Future, pending};
use std::pin::{Pin, pin};
use std::rc::Rc;

use futures_channel::mpsc::UnboundedReceiver;
use futures_util::StreamExt;
use futures_util::future::{self, Either};
use futures_util::stream;

use crate::daemon::{Availability, Daemon, Device, Error, Event, Events};
use crate::devices::{Outcome, Request, apply_event, perform};
use crate::rule::{Rule, Target};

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
    /// A stable name for the QML to switch on: no UI text, see ADR 0006.
    #[must_use]
    pub const fn key(&self) -> &'static str {
        match self {
            Self::Connecting => "connecting",
            Self::Connected { .. } => "connected",
            Self::NotRunning => "notRunning",
            Self::NotInstalled => "notInstalled",
            Self::Incompatible(_) => "incompatible",
            Self::ReadsDenied => "readsDenied",
            Self::Error(_) => "error",
        }
    }

    /// The system's own words for what went wrong, for the states that have any.
    #[must_use]
    pub fn detail(&self) -> &str {
        match self {
            Self::Incompatible(why) | Self::Error(why) => why,
            _ => "",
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
            Error::NotRunning => Self::NotRunning,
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
}

/// What the UI can ask of [`run`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    /// Try again now, whatever the state.
    Retry,
    /// Do something to a device. Answered by one [`Update::Finished`], always.
    Act(Request),
}

/// Input devices `USBGuard` cannot see (built-in keyboards, Bluetooth) that the lock-out guard counts
/// as still working. Zero until the bridge reads `/sys/class/input` (#11): the guard then warns
/// whenever blocking leaves no USB input device, which errs towards asking.
pub(crate) const OTHER_INPUTS: usize = 0;

/// The bus, as [`run`] needs it. [`SystemBus`](crate::daemon::SystemBus) is the real one.
pub trait Connector {
    type Daemon: Daemon + 'static;

    /// Whether the daemon runs, is installed but stopped, or is missing. Must never start it.
    fn availability(&self) -> impl Future<Output = Result<Availability, Error>> + Send;

    /// Connects to a running daemon.
    fn connect(&self) -> impl Future<Output = Result<Self::Daemon, Error>> + Send;

    /// `DaemonStarted` and `DaemonStopped` as the name `org.usbguard1` changes owner. Works while no
    /// daemon runs; other events on the stream are ignored.
    fn owner_events(&self) -> impl Future<Output = Result<Events, Error>> + Send;
}

enum Trigger {
    Retry,
    Started,
    Stopped,
}

/// A running request.
struct Acting {
    request: Request,
    future: Pin<Box<dyn Future<Output = Outcome>>>,
}

/// What the loop holds while connected.
struct Session<D: Daemon> {
    daemon: Rc<D>,
    events: Events,
    devices: Vec<Device>,
    policy_empty: bool,
    acting: Option<Acting>,
}

enum Step {
    Event(Event),
    Done(Outcome),
}

impl<D: Daemon + 'static> Session<D> {
    fn start(&mut self, request: Request) {
        let daemon = Rc::clone(&self.daemon);
        let devices = self.devices.clone();
        let asked = request.clone();
        self.acting = Some(Acting {
            request,
            future: Box::pin(
                async move { perform(&*daemon, &devices, &asked, OTHER_INPUTS).await },
            ),
        });
    }

    /// The next signal, or the end of the running request, whichever comes first.
    async fn step(&mut self) -> Step {
        loop {
            let Self { events, acting, .. } = self;
            let done = async {
                match acting {
                    Some(acting) => acting.future.as_mut().await,
                    None => pending().await,
                }
            };
            match future::select(pin!(done), events.next()).await {
                Either::Left((outcome, _)) => return Step::Done(outcome),
                Either::Right((Some(event), _)) => return Step::Event(event),
                // the stream ended: the owner events notice the daemon going, so just stop listening
                Either::Right((None, _)) => *events = Box::pin(stream::pending()),
            }
        }
    }
}

enum Wake {
    Trigger(Trigger),
    Act(Request),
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
    mut commands: UnboundedReceiver<Command>,
    mut report: impl FnMut(Update),
) {
    loop {
        match connector.owner_events().await {
            Ok(mut owner) => {
                if watch(connector, &mut owner, &mut commands, &mut report).await {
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
                Some(Command::Act(request)) => not_connected(&mut report, request),
            }
        }
    }
}

fn not_connected(report: &mut impl FnMut(Update), request: Request) {
    report(Update::Finished {
        request,
        outcome: Outcome::Failed {
            error: Error::NotRunning,
            policy_changed: false,
        },
    });
}

/// The loop proper. `true` when the commands ended, `false` when the bus stream did.
async fn watch<C: Connector>(
    connector: &C,
    owner: &mut Events,
    commands: &mut UnboundedReceiver<Command>,
    report: &mut impl FnMut(Update),
) -> bool {
    let mut pending = Some(Trigger::Retry);
    let mut session: Option<Session<C::Daemon>> = None;
    loop {
        let trigger = match pending.take() {
            Some(trigger) => trigger,
            None => match next(owner, commands, session.as_mut()).await {
                Ok(Wake::Trigger(trigger)) => trigger,
                Ok(Wake::Act(request)) => {
                    act(session.as_mut(), request, report);
                    continue;
                }
                Ok(Wake::Session(step)) => {
                    if let Some(session) = session.as_mut() {
                        advance(session, step, report);
                    }
                    continue;
                }
                Err(commands_ended) => return commands_ended,
            },
        };
        // the daemon's handles are void from here on, and so is a request in flight
        if let Some(acting) = session.take().and_then(|s| s.acting) {
            not_connected(report, acting.request);
        }
        match trigger {
            Trigger::Stopped => report(Update::State(State::NotRunning)),
            Trigger::Started | Trigger::Retry => {
                report(Update::State(State::Connecting));
                let mut attempt = pin!(attempt(connector));
                loop {
                    match future::select(
                        attempt.as_mut(),
                        pin!(next::<C::Daemon>(owner, commands, None)),
                    )
                    .await
                    {
                        Either::Left((Ok(connected), _)) => {
                            report(Update::Policy {
                                empty: connected.policy_empty,
                            });
                            report(Update::State(State::Connected {
                                devices: connected.devices.clone(),
                            }));
                            session = Some(connected);
                            break;
                        }
                        Either::Left((Err(state), _)) => {
                            report(Update::State(state));
                            break;
                        }
                        Either::Right((Ok(Wake::Trigger(trigger)), _)) => {
                            pending = Some(trigger);
                            break;
                        }
                        Either::Right((Ok(Wake::Act(request)), _)) => {
                            not_connected(report, request);
                        }
                        Either::Right((Ok(Wake::Session(_)), _)) => {}
                        Either::Right((Err(commands_ended), _)) => return commands_ended,
                    }
                }
            }
        }
    }
}

fn act<D: Daemon + 'static>(
    session: Option<&mut Session<D>>,
    request: Request,
    report: &mut impl FnMut(Update),
) {
    match session {
        None => not_connected(report, request),
        Some(session) if session.acting.is_some() => report(Update::Finished {
            request,
            outcome: Outcome::Busy,
        }),
        Some(session) => session.start(request),
    }
}

fn advance<D: Daemon>(session: &mut Session<D>, step: Step, report: &mut impl FnMut(Update)) {
    match step {
        Step::Event(event) => {
            if apply_event(&mut session.devices, &event) {
                report(Update::Devices(session.devices.clone()));
            }
        }
        Step::Done(outcome) => {
            if let Some(acting) = session.acting.take() {
                report(Update::Finished {
                    request: acting.request,
                    outcome,
                });
            }
        }
    }
}

/// The next thing to react to; `Err(true)` when the commands ended, `Err(false)` when the bus did.
async fn next<D: Daemon + 'static>(
    owner: &mut Events,
    commands: &mut UnboundedReceiver<Command>,
    mut session: Option<&mut Session<D>>,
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
                Either::Right((Some(Command::Act(request)), _)) => return Ok(Wake::Act(request)),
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

/// One go at connecting: ask the bus, connect, follow the signals, list the devices.
async fn attempt<C: Connector>(connector: &C) -> Result<Session<C::Daemon>, State> {
    match connector.availability().await {
        Ok(Availability::Running) => {}
        Ok(Availability::Stopped) => return Err(State::NotRunning),
        Ok(Availability::NotInstalled) => return Err(State::NotInstalled),
        Err(error) => return Err(State::from_error(error)),
    }
    let daemon = connector.connect().await.map_err(State::from_error)?;
    // listening first, so a device that appears during the listing is not missed
    let events = daemon.events().await.map_err(State::from_error)?;
    let devices = daemon
        .list_devices(&Rule::new(Target::Match))
        .await
        .map_err(State::from_read_error)?;
    let policy_empty = daemon
        .list_rules(None)
        .await
        .map_err(State::from_read_error)?
        .is_empty();
    Ok(Session {
        daemon: Rc::new(daemon),
        events,
        devices,
        policy_empty,
        acting: None,
    })
}

#[cfg(test)]
mod tests;
