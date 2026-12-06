//! A session bus with the desktop's services on it, as far as `desktop` talks to them, served on
//! one end of a socket pair. A peer-to-peer connection has no bus to name its ends, so the fake
//! answers `GetNameOwner` itself and writes the sender of each signal it sends, as a bus would.

use std::os::unix::net::UnixStream;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use zbus::{Connection, connection, fdo, interface};

/// The unique name the services' owner has on the fake bus.
pub const OWNER: &str = ":1.42";
/// Some other process of the session.
pub const STRANGER: &str = ":1.666";
/// The app's own unique name on the fake bus.
pub const APP: &str = ":1.7";
const BUS: &str = "org.freedesktop.DBus";

/// What the fake's services hold and were asked.
#[derive(Default)]
pub struct State {
    /// The `replaces_id` of each `Notify`.
    pub replaced: Vec<u32>,
    /// The id the last `Notify` gave.
    pub last_id: u32,
    /// The screen saver's `GetActive`.
    pub locked: bool,
    /// GNOME's screen saver's `GetActive`.
    pub gnome_locked: bool,
    /// The names nobody owns.
    pub absent: Vec<String>,
    /// logind's `LockedHint`; `None` for a logind without the property.
    pub hint: Option<bool>,
    /// How many times `LockedHint` was read.
    pub reads: u32,
    /// What the fake refuses to do, besides the watcher taking items.
    pub refusal: Refusal,
    /// The items the watcher was asked to take.
    pub items: Vec<String>,
    /// The watcher's `IsStatusNotifierHostRegistered`; `None` for a watcher without the property.
    pub host: Option<bool>,
    /// The watcher takes no item.
    pub refuses_items: bool,
    /// The `session_handle_token` of each `CreateMonitor`.
    pub monitors: Vec<String>,
    /// The session handle of each `QueryEndResponse`.
    pub answered: Vec<String>,
    /// The `message` of each `SetStatus` of the Background portal.
    pub statuses: Vec<String>,
}

/// What a fake service refuses or answers with an error.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Refusal {
    #[default]
    Nothing,
    /// The screen saver's `GetActive` answers an error, as an inhibit-only server's does.
    SaverInhibitOnly,
    /// The screen saver's `GetActive` fails in some other way than an inhibit-only server's.
    SaverBroken,
    /// logind does not know the app's process, so its session is found through the `auto` one.
    LogindKnowsNoProcess,
    /// logind refuses to say which session is the app's.
    LogindRefuses,
    /// The Inhibit portal refuses `CreateMonitor`.
    Monitor,
}

type Shared = Arc<Mutex<State>>;

struct Bus(Shared);

#[interface(name = "org.freedesktop.DBus")]
impl Bus {
    fn get_name_owner(&self, name: &str) -> fdo::Result<String> {
        if name.starts_with("org.") && !lock(&self.0).absent.iter().any(|absent| absent == name) {
            Ok(OWNER.to_owned())
        } else {
            Err(fdo::Error::NameHasNoOwner(name.to_owned()))
        }
    }
}

struct Notifications(Shared);

// why: the interface macro serves every method from &self and reads each argument into an owned value
#[expect(
    clippy::unused_self,
    clippy::needless_pass_by_value,
    reason = "the interface macro fixes these signatures"
)]
#[interface(name = "org.freedesktop.Notifications")]
impl Notifications {
    fn get_capabilities(&self) -> Vec<String> {
        vec!["body".to_owned(), "actions".to_owned()]
    }

    // why: the method's arguments are the specification's
    #[expect(
        clippy::too_many_arguments,
        reason = "the interface macro fixes these signatures"
    )]
    fn notify(
        &self,
        app_name: &str,
        replaces_id: u32,
        app_icon: &str,
        summary: &str,
        body: &str,
        actions: Vec<String>,
        hints: std::collections::HashMap<String, zbus::OwnedVariant>,
        expire_timeout: i32,
    ) -> u32 {
        log::debug!(
            "{app_name} notifies {summary}: {body} ({app_icon}, {actions:?}, {} hints, {expire_timeout})",
            hints.len()
        );
        let mut state = lock(&self.0);
        state.replaced.push(replaces_id);
        state.last_id += 1;
        state.last_id
    }

    fn close_notification(&self, id: u32) {
        log::debug!("notification {id} closed");
    }
}

struct ScreenSaver(Shared);

#[interface(name = "org.freedesktop.ScreenSaver")]
impl ScreenSaver {
    fn get_active(&self) -> fdo::Result<bool> {
        let state = lock(&self.0);
        if state.refusal == Refusal::SaverInhibitOnly {
            return Err(fdo::Error::NotSupported("inhibit only".to_owned()));
        }
        if state.refusal == Refusal::SaverBroken {
            return Err(fdo::Error::Failed("not ready".to_owned()));
        }
        Ok(state.locked)
    }
}

struct GnomeScreenSaver(Shared);

#[interface(name = "org.gnome.ScreenSaver")]
impl GnomeScreenSaver {
    fn get_active(&self) -> bool {
        lock(&self.0).gnome_locked
    }
}

/// The path of the app's session on the fake logind.
pub const SESSION: &str = "/org/freedesktop/login1/session/_32";

struct Manager(Shared);

#[interface(name = "org.freedesktop.login1.Manager")]
impl Manager {
    #[zbus(name = "GetSessionByPID")]
    fn get_session_by_pid(&self, pid: u32) -> fdo::Result<zbus::OwnedObjectPath> {
        log::debug!("the session of process {pid} asked for");
        let state = lock(&self.0);
        if matches!(
            state.refusal,
            Refusal::LogindRefuses | Refusal::LogindKnowsNoProcess
        ) {
            return Err(fdo::Error::AccessDenied("not for you".to_owned()));
        }
        zbus::OwnedObjectPath::try_from(SESSION).map_err(|e| fdo::Error::Failed(e.to_string()))
    }

    fn get_session(&self, id: &str) -> fdo::Result<zbus::OwnedObjectPath> {
        if lock(&self.0).refusal == Refusal::LogindRefuses || id != "32" {
            return Err(fdo::Error::AccessDenied("not for you".to_owned()));
        }
        zbus::OwnedObjectPath::try_from(SESSION).map_err(|e| fdo::Error::Failed(e.to_string()))
    }
}

struct Session(Shared);

// why: the interface macro serves every property from &self
#[expect(
    clippy::unused_self,
    reason = "the interface macro fixes these signatures"
)]
#[interface(name = "org.freedesktop.login1.Session")]
impl Session {
    #[zbus(property)]
    fn locked_hint(&self) -> fdo::Result<bool> {
        let mut state = lock(&self.0);
        state.reads += 1;
        state
            .hint
            .ok_or_else(|| fdo::Error::UnknownProperty("no such property".to_owned()))
    }

    #[zbus(property)]
    fn id(&self) -> String {
        "32".to_owned()
    }
}

struct Inhibit(Shared);

// why: the interface macro reads each argument into an owned value
#[expect(
    clippy::needless_pass_by_value,
    reason = "the interface macro fixes these signatures"
)]
#[interface(name = "org.freedesktop.portal.Inhibit")]
impl Inhibit {
    fn create_monitor(
        &self,
        window: &str,
        options: std::collections::HashMap<String, zbus::OwnedVariant>,
    ) -> fdo::Result<zbus::OwnedObjectPath> {
        log::debug!("monitor asked for by window {window:?}");
        let token = options
            .get("session_handle_token")
            .and_then(|token| String::try_from(token.clone()).ok())
            .ok_or_else(|| fdo::Error::InvalidArgs("no session_handle_token".to_owned()))?;
        let mut state = lock(&self.0);
        if state.refusal == Refusal::Monitor {
            return Err(fdo::Error::Failed("no monitors".to_owned()));
        }
        state.monitors.push(token);
        zbus::OwnedObjectPath::try_from("/org/freedesktop/portal/desktop/request/1_7/r")
            .map_err(|e| fdo::Error::Failed(e.to_string()))
    }

    fn query_end_response(&self, session_handle: zbus::OwnedObjectPath) {
        lock(&self.0).answered.push(session_handle.to_string());
    }
}

struct Background(Shared);

// why: the interface macro reads each argument into an owned value
#[expect(
    clippy::needless_pass_by_value,
    reason = "the interface macro fixes these signatures"
)]
#[interface(name = "org.freedesktop.portal.Background")]
impl Background {
    /// As the portal does: a message over 96 characters is refused.
    fn set_status(
        &self,
        options: std::collections::HashMap<String, zbus::OwnedVariant>,
    ) -> fdo::Result<()> {
        let message = options
            .get("message")
            .and_then(|message| String::try_from(message.clone()).ok())
            .ok_or_else(|| fdo::Error::InvalidArgs("no message".to_owned()))?;
        if message.chars().count() > 96 {
            return Err(fdo::Error::InvalidArgs("message too long".to_owned()));
        }
        lock(&self.0).statuses.push(message);
        Ok(())
    }
}

struct Watcher(Shared);

#[interface(name = "org.kde.StatusNotifierWatcher")]
impl Watcher {
    fn register_status_notifier_item(&self, service: &str) -> fdo::Result<()> {
        let mut state = lock(&self.0);
        if state.refuses_items {
            return Err(fdo::Error::Failed("no items taken".to_owned()));
        }
        state.items.push(service.to_owned());
        Ok(())
    }

    #[zbus(property)]
    fn is_status_notifier_host_registered(&self) -> fdo::Result<bool> {
        lock(&self.0)
            .host
            .ok_or_else(|| fdo::Error::UnknownProperty("no such property".to_owned()))
    }
}

fn lock(shared: &Shared) -> MutexGuard<'_, State> {
    shared.lock().unwrap()
}

/// The fake's end of the socket pair, and what its services hold.
pub struct Desk {
    conn: Connection,
    state: Shared,
}

impl Desk {
    /// Serves the fake with `state` and returns it with the app's end.
    ///
    /// The interfaces are served as the connection is built: served afterwards, a call the app
    /// makes at once may come before the object server listens, and is never answered (#64).
    pub async fn serve(state: State) -> (Self, Connection) {
        let state = Arc::new(Mutex::new(state));
        let (server_end, client_end) = UnixStream::pair().unwrap();
        let server = connection::Builder::unix_stream(server_end)
            .server(zbus::Guid::generate())
            .p2p()
            .serve_at("/org/freedesktop/DBus", Bus(Arc::clone(&state)))
            .serve_at(
                "/org/gnome/ScreenSaver",
                GnomeScreenSaver(Arc::clone(&state)),
            )
            .serve_at("/org/freedesktop/login1", Manager(Arc::clone(&state)))
            .serve_at(SESSION, Session(Arc::clone(&state)))
            .serve_at(
                "/org/freedesktop/login1/session/auto",
                Session(Arc::clone(&state)),
            )
            .serve_at(
                "/org/freedesktop/Notifications",
                Notifications(Arc::clone(&state)),
            )
            .serve_at(
                "/org/freedesktop/ScreenSaver",
                ScreenSaver(Arc::clone(&state)),
            )
            .serve_at("/StatusNotifierWatcher", Watcher(Arc::clone(&state)))
            .serve_at(
                "/org/freedesktop/portal/desktop",
                Inhibit(Arc::clone(&state)),
            )
            .serve_at(
                "/org/freedesktop/portal/desktop",
                Background(Arc::clone(&state)),
            );
        let client = connection::Builder::unix_stream(client_end).p2p();
        let (conn, client) = futures_util::try_join!(server.build(), client.build()).unwrap();
        (Self { conn, state }, client)
    }

    pub fn state(&self) -> MutexGuard<'_, State> {
        lock(&self.state)
    }

    /// Sends the app a signal as `sender`'s.
    pub async fn signal<B>(&self, sender: &str, path: &str, interface: &str, member: &str, body: &B)
    where
        B: serde::Serialize + zbus::DynamicType,
    {
        let message = zbus::Message::signal(path, interface, member)
            .sender(sender)
            .destination(APP)
            .build(body)
            .unwrap();
        self.conn.send(&message).await.unwrap();
    }

    /// A call from the app to the fake and its answer: the fake reads it after everything the
    /// app sent before.
    pub async fn round_trip(&self, app: &Connection) {
        let _: String = crate::daemon::call_on(
            app,
            BUS,
            "/org/freedesktop/DBus",
            BUS,
            "GetNameOwner",
            zbus::proxy::MethodFlags::empty(),
            &(BUS,),
        )
        .await
        .unwrap();
    }

    /// Tells the app that `name` went from the fake's owner to `new` (empty: to nobody).
    pub async fn owner_changed(&self, name: &str, new: &str) {
        self.signal(
            BUS,
            "/org/freedesktop/DBus",
            BUS,
            "NameOwnerChanged",
            &(name, OWNER, new),
        )
        .await;
    }
}

/// What `future` gives, or a panic when it gives nothing in ten seconds: a test waiting for a
/// signal that was dropped fails instead of hanging.
pub async fn within<T>(future: impl Future<Output = T>) -> T {
    crate::desktop::within(Duration::from_secs(10), future)
        .await
        .expect("nothing came in ten seconds")
}
