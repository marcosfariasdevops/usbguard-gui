//! One app per session (#15): the first run owns the app id on the session bus; a second asks it
//! to show its window, passing on the activation token its launcher gave it (so Wayland lets the
//! window come to the front), and exits. A launch for an action of the desktop file
//! ([`Action`], ADR 0033) asks the first to do it instead, and the window stays as it is. The
//! Flatpak may own its own id without a permission (ADR 0005).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use zbus::fdo::{RequestNameFlags, RequestNameReply};
use zbus::{Connection, Variant, connection, interface};

use super::Event;
use super::action::Action;
use super::proxy::ApplicationProxy;
use crate::daemon::wire;

/// Where the running app `app_id` answers `org.freedesktop.Application`: the id with its dots as
/// slashes (and a `-`, which a path cannot hold, as `_`), as `GApplication` makes it.
#[must_use]
pub fn object_path(app_id: &str) -> String {
    format!("/{}", app_id.replace('.', "/").replace('-', "_"))
}

/// How long a second launch waits for the first to answer before it runs on its own.
const ANSWER_WITHIN: Duration = Duration::from_secs(5);

/// What [`claim`] found.
pub enum Claim {
    /// This is the first: keep the [`Owner`] and hand it to the desktop thread.
    First(Owner),
    /// Another app was running and was asked to show its window, or to do the action.
    Raised,
    /// Another app owns the name but did not answer in time: do not start a second one.
    Unanswered,
    /// No session bus: run without a single-instance guard.
    Alone,
}

/// The first app's connection, which owns the name and already serves the interface, and the
/// [`Gate`] its requests wait at until the app can act on them.
pub struct Owner {
    pub conn: Connection,
    pub gate: Gate,
}

enum Slot {
    Waiting(Vec<Event>),
    Open(Arc<dyn Fn(Event) + Send + Sync>),
}

/// Holds the events a second launch causes before the app is ready for them, then passes them on.
#[derive(Clone)]
pub struct Gate(Arc<Mutex<Slot>>);

impl Default for Gate {
    fn default() -> Self {
        Self(Arc::new(Mutex::new(Slot::Waiting(Vec::new()))))
    }
}

impl Gate {
    fn slot(&self) -> std::sync::MutexGuard<'_, Slot> {
        // why: nothing panics while holding the lock, so it is never poisoned; if it were, the data is still plain
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Reports `event` to the app, or keeps it until [`Gate::open`].
    pub fn report(&self, event: Event) {
        let report = match &mut *self.slot() {
            Slot::Waiting(queued) => {
                queued.push(event);
                return;
            }
            Slot::Open(report) => Arc::clone(report),
        };
        report(event);
    }

    /// The app is ready: reports what was kept, then everything after it.
    pub fn open(&self, report: &Arc<dyn Fn(Event) + Send + Sync>) {
        let queued = match std::mem::replace(&mut *self.slot(), Slot::Open(Arc::clone(report))) {
            Slot::Waiting(queued) => queued,
            Slot::Open(_) => Vec::new(),
        };
        for event in queued {
            report(event);
        }
    }
}

/// Claims `app_id` on the session bus, or hands `token` to the app that holds it, with the
/// `action` this launch is for when it is for one.
///
/// The interface is served before the name is requested, so a second launch that calls as soon as
/// the name is owned gets an answer (zbus drops a call that arrives before it serves the object).
#[must_use]
pub fn claim(app_id: &str, token: Option<&str>, action: Option<Action>) -> Claim {
    futures_executor::block_on(async {
        let gate = Gate::default();
        let application = Application {
            report: {
                let gate = gate.clone();
                Arc::new(move |event| gate.report(event))
            },
        };
        let path = object_path(app_id);
        let builder = connection::Builder::session().serve_at(path.as_str(), application);
        let Ok(conn) = builder.build().await else {
            return Claim::Alone;
        };
        match conn
            .request_name_with_flags(app_id, RequestNameFlags::DO_NOT_QUEUE)
            .await
        {
            Ok(RequestNameReply::PrimaryOwner | RequestNameReply::AlreadyOwner) => {
                Claim::First(Owner { conn, gate })
            }
            // zbus reports a name someone else holds as NameTaken rather than as the Exists reply
            Ok(RequestNameReply::Exists | RequestNameReply::InQueue)
            | Err(zbus::Error::NameTaken) => {
                let data: HashMap<&str, Variant<'_>> = token
                    .iter()
                    .map(|t| ("activation-token", Variant::from(*t)))
                    .collect();
                match activate(&conn, app_id, action, &data, ANSWER_WITHIN).await {
                    Ok(()) => Claim::Raised,
                    // starting anyway would run two keepers, trays and writers of the state (ADR 0009)
                    Err(error) => {
                        log::warn!("the running app did not answer: {error}");
                        Claim::Unanswered
                    }
                }
            }
            Err(_) => Claim::Alone,
        }
    })
}

/// Calls `Activate` on the app that owns `app_id`, or `ActivateAction` for `action`, giving up
/// after `within`.
pub(crate) async fn activate(
    conn: &Connection,
    app_id: &str,
    action: Option<Action>,
    data: &HashMap<&str, Variant<'_>>,
    within: Duration,
) -> Result<(), String> {
    let path = object_path(app_id);
    let call = async {
        let app = wire(ApplicationProxy::new(conn, app_id, path.as_str()).await)?;
        match action {
            Some(action) => wire(app.activate_action(action.name(), &[], data).await),
            None => wire(app.activate(data).await),
        }
    };
    match super::within(within, call).await {
        Some(answer) => answer.map_err(|e| e.to_string()),
        None => Err(format!("no answer in {within:?}")),
    }
}

/// `org.freedesktop.Application` on the first app, reporting [`Event::Raise`] and, for an action
/// of the desktop file, [`Event::Action`].
pub struct Application {
    pub report: Arc<dyn Fn(Event) + Send + Sync>,
}

fn token(data: &HashMap<String, Variant<'_>>) -> String {
    data.get("activation-token")
        .and_then(|v| String::try_from(v.clone()).ok())
        .unwrap_or_default()
}

// why: zbus's interface macro reads each argument off the wire into an owned value
#[expect(
    clippy::needless_pass_by_value,
    reason = "zbus's interface macro fixes these signatures"
)]
#[interface(name = "org.freedesktop.Application")]
impl Application {
    fn activate(&self, platform_data: HashMap<String, Variant<'_>>) {
        (self.report)(Event::Raise(token(&platform_data)));
    }

    fn open(&self, uris: Vec<String>, platform_data: HashMap<String, Variant<'_>>) {
        log::debug!("asked to open {} files; it opens none", uris.len());
        (self.report)(Event::Raise(token(&platform_data)));
    }

    fn activate_action(
        &self,
        action_name: String,
        parameter: Vec<Variant<'_>>,
        platform_data: HashMap<String, Variant<'_>>,
    ) {
        log::debug!(
            "asked for action {action_name} ({} parameters, {} platform data)",
            parameter.len(),
            platform_data.len()
        );
        // the window stays as it is: the action changes the state, as the status icon's menu does
        match Action::from_name(&action_name) {
            Some(action) => (self.report)(Event::Action(action)),
            None => log::warn!("asked for an action the app does not have: {action_name}"),
        }
    }
}
