//! Whether the app can reach `usbguard-daemon`, and the loop that keeps that answer true (ADR 0004).
//!
//! [`run`] is the whole connection state machine, with no Qt and no runtime of its own: a future a
//! thread drives, reporting each [`State`] it enters to a callback. It reacts to the bus, not to a
//! timer: when `org.usbguard1` loses its owner the state is [`State::NotRunning`], and when the name
//! returns it connects again and lists the devices again, because device ids change across daemon
//! restarts. A call that hangs only delays the answer to that call; a newer trigger (the name
//! changing, [`Command::Retry`]) drops the call and starts over.
//!
//! The bus is behind [`Connector`] so the tests drive the loop against a [`FakeDaemon`].
//!
//! [`FakeDaemon`]: crate::daemon::FakeDaemon

use std::future::Future;
use std::pin::pin;

use futures_channel::mpsc::UnboundedReceiver;
use futures_util::StreamExt;
use futures_util::future::{self, Either};

use crate::daemon::{Availability, Daemon, Device, Error, Event, Events};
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
    /// Anything else: no system bus, a refused call, a polkit denial. The text is the system's own.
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

    fn from_error(error: Error) -> Self {
        match error {
            Error::NotRunning => Self::NotRunning,
            Error::Incompatible(why) => Self::Incompatible(why),
            other => Self::Error(other.to_string()),
        }
    }
}

/// What the UI can ask of [`run`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    /// Try again now, whatever the state.
    Retry,
}

/// The bus, as [`run`] needs it. [`SystemBus`](crate::daemon::SystemBus) is the real one.
pub trait Connector {
    type Daemon: Daemon;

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

/// Runs until `commands` is dropped. Every state entered goes to `report`, in order.
pub async fn run<C: Connector>(
    connector: &C,
    mut commands: UnboundedReceiver<Command>,
    mut report: impl FnMut(State),
) {
    loop {
        match connector.owner_events().await {
            Ok(mut owner) => {
                if watch(connector, &mut owner, &mut commands, &mut report).await {
                    return;
                }
                report(State::Error("the bus connection closed".to_owned()));
            }
            Err(error) => report(State::from_error(error)),
        }
        // Nothing to listen to: only the user can make it worth trying again.
        if commands.next().await.is_none() {
            return;
        }
    }
}

/// The loop proper. `true` when the commands ended, `false` when the bus stream did.
async fn watch<C: Connector>(
    connector: &C,
    owner: &mut Events,
    commands: &mut UnboundedReceiver<Command>,
    report: &mut impl FnMut(State),
) -> bool {
    let mut pending = Some(Trigger::Retry);
    loop {
        let trigger = match pending.take() {
            Some(trigger) => trigger,
            None => match next(owner, commands).await {
                Ok(trigger) => trigger,
                Err(commands_ended) => return commands_ended,
            },
        };
        match trigger {
            Trigger::Stopped => report(State::NotRunning),
            Trigger::Started | Trigger::Retry => {
                report(State::Connecting);
                let attempt = pin!(attempt(connector));
                match future::select(attempt, pin!(next(owner, commands))).await {
                    Either::Left((state, _)) => report(state),
                    Either::Right((Ok(trigger), _)) => pending = Some(trigger),
                    Either::Right((Err(commands_ended), _)) => return commands_ended,
                }
            }
        }
    }
}

/// The next thing to react to; `Err(true)` when the commands ended, `Err(false)` when the bus did.
async fn next(
    owner: &mut Events,
    commands: &mut UnboundedReceiver<Command>,
) -> Result<Trigger, bool> {
    loop {
        match future::select(owner.next(), commands.next()).await {
            Either::Left((Some(Event::DaemonStarted), _)) => return Ok(Trigger::Started),
            Either::Left((Some(Event::DaemonStopped), _)) => return Ok(Trigger::Stopped),
            Either::Left((Some(_), _)) => {}
            Either::Left((None, _)) => return Err(false),
            Either::Right((Some(Command::Retry), _)) => return Ok(Trigger::Retry),
            Either::Right((None, _)) => return Err(true),
        }
    }
}

/// One go at connecting: ask the bus, connect, list the devices. Drops nothing it was handed.
async fn attempt<C: Connector>(connector: &C) -> State {
    match connector.availability().await {
        Ok(Availability::Running) => {}
        Ok(Availability::Stopped) => return State::NotRunning,
        Ok(Availability::NotInstalled) => return State::NotInstalled,
        Err(error) => return State::from_error(error),
    }
    let daemon = match connector.connect().await {
        Ok(daemon) => daemon,
        Err(error) => return State::from_error(error),
    };
    match daemon.list_devices(&Rule::new(Target::Match)).await {
        Ok(devices) => State::Connected { devices },
        Err(error) => State::from_error(error),
    }
}

#[cfg(test)]
mod tests;
