//! The desktop around the window (ADR 0008): the tray icon and its menu, notifications, and the
//! screen lock, all on the session bus with `zbus` (the screen lock also reads logind on the system
//! bus), as the daemon client is on the system bus.
//!
//! The text the user reads is written by the session and comes here as data ([`Look`],
//! [`MenuItem`], [`Note`]), so this module translates nothing (ADR 0026). In the Flatpak, notifications and the
//! screen lock go through their portals, which need no permission; natively through
//! `org.freedesktop.Notifications` and the screen lock sources of ADR 0029 (ADR 0005).
//!
//! [`Desktop::start`] runs it all on its own thread and reports each [`Event`] to a callback,
//! from that thread or from `zbus`'s; [`Desktop`] takes the app's requests from any thread. The
//! session reaches it through its desktop seam (ADR 0024), whose default implementation this is.

pub mod action;
pub mod autostart;
pub mod background;
pub mod instance;
mod notify;
mod owner;
mod proxy;
mod screen;
pub mod status;
#[cfg(test)]
mod tests;
mod tray;

use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use futures_channel::mpsc::{UnboundedSender, unbounded};
use futures_util::StreamExt;
use futures_util::future::{self, Either};
use futures_util::stream::{self, BoxStream};
use zbus::Connection;

use crate::daemon::DeviceTarget;
use crate::devices::{Kind, Row};
use crate::policy::Scope;

pub use notify::{Note, NoteAction};
pub use tray::{Look, MenuItem};

/// Something the desktop told the app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// Whether a tray shows the icon: a `StatusNotifierWatcher` took the item and a host draws
    /// it. False until one does; it can come and go with the panel.
    TrayAvailable(bool),
    /// The icon was clicked.
    Activated,
    /// A menu item was chosen, by its key.
    Triggered(String),
    /// A notification's button (or its body, as `default`) was chosen.
    NotificationAction { key: String, action: String },
    /// Whether the screen is locked now.
    ScreenLocked(bool),
    /// Whether the desktop tells of the screen lock at all (ADR 0029).
    ScreenLockAvailable(bool),
    /// Another launch asked this app to show its window, with the activation token it was given
    /// (empty when none).
    Raise(String),
    /// Another launch, or the desktop, asked for an action of the desktop file (ADR 0033).
    Action(action::Action),
}

/// What the app asks of the desktop.
#[derive(Clone, Debug, PartialEq)]
enum Request {
    /// Put up the tray item, when the thread started without one.
    PutUpTray,
    Tray(Look, Vec<MenuItem>),
    Notify(String, Note),
    Close(String),
    /// Set the Background portal's status message, in the Flatpak.
    Status(String),
}

/// Whether the app runs in the Flatpak sandbox, where the portals stand in for host services.
#[must_use]
pub fn sandboxed() -> bool {
    std::path::Path::new("/.flatpak-info").exists()
}

/// One device as the window describes it: the list's cleaned strings, never its serial.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceSummary {
    pub label: String,
    pub vendor: String,
    pub port: String,
    /// The first kind of the device, [`Kind::Other`] when it has none.
    pub kind: Kind,
    /// How wide Allow always is for it.
    pub scope: Scope,
    /// What the daemon does with it.
    pub state: DeviceTarget,
    pub input: bool,
}

/// What the window says of `row`.
#[must_use]
pub fn describe_row(row: &Row) -> DeviceSummary {
    DeviceSummary {
        label: row.label().to_owned(),
        vendor: row.vendor.clone(),
        port: row.port.clone(),
        kind: row.kinds.first().copied().unwrap_or(Kind::Other),
        scope: row.scope,
        state: row.state,
        input: row.input,
    }
}

/// The handle to the desktop thread. Dropping it ends the thread.
pub struct Desktop {
    requests: UnboundedSender<Request>,
}

impl Desktop {
    /// Starts the thread: connects to the session bus (or uses the `owner`, the connection that owns the app
    /// id, see [`instance::claim`]), puts up the tray item of the app `app_id` when `tray`, follows the
    /// notifications and the screen lock. `events` is called from that thread and from `zbus`'s.
    #[must_use]
    pub fn start(
        owner: Option<instance::Owner>,
        app_id: &str,
        tray: bool,
        events: impl Fn(Event) + Send + Sync + 'static,
    ) -> Self {
        let (requests, receiver) = unbounded();
        let app_id = app_id.to_owned();
        let events: std::sync::Arc<dyn Fn(Event) + Send + Sync> = std::sync::Arc::new(events);
        let told = std::sync::Arc::clone(&events);
        let spawned = thread::Builder::new()
            .name("usbguard-desktop".to_owned())
            .spawn(move || {
                futures_executor::block_on(run(owner, &app_id, tray, receiver, move |event| {
                    told(event);
                }));
            });
        if let Err(error) = spawned {
            log::error!("cannot start the desktop thread: {error}");
            // nothing follows the lock then
            events(Event::ScreenLockAvailable(false));
        }
        Self { requests }
    }

    /// Puts up the tray item, for a thread started without one: the app took over the background
    /// part (ADR 0024). Nothing changes when it is up already.
    pub fn put_up_tray(&self) {
        self.send(Request::PutUpTray);
    }

    /// Shows the tray icon this way with this menu.
    pub fn tray(&self, look: Look, menu: Vec<MenuItem>) {
        self.send(Request::Tray(look, menu));
    }

    /// Shows a notification, or replaces the one with the same `key`.
    pub fn notify(&self, key: &str, note: Note) {
        self.send(Request::Notify(key.to_owned(), note));
    }

    /// Withdraws the notification with this key, if it is still shown.
    pub fn close(&self, key: &str) {
        self.send(Request::Close(key.to_owned()));
    }

    /// Says `message` as the app's status where the desktop lists the apps that run in the
    /// background: the Background portal's status message in the Flatpak ([`status`]), nothing
    /// natively, where no such list is served.
    pub fn status(&self, message: &str) {
        self.send(Request::Status(message.to_owned()));
    }

    fn send(&self, request: Request) {
        // why: a send fails only when the thread has ended, and then there is nothing to ask
        self.requests.unbounded_send(request).ok();
    }
}

/// What `future` gives, or `None` when it gives nothing within `limit`.
pub(crate) async fn within<T>(limit: Duration, future: impl Future<Output = T>) -> Option<T> {
    let (late, timer) = futures_channel::oneshot::channel::<()>();
    let (done, waiting) = mpsc::channel::<()>();
    // why: the crate has no async timer; the thread ends as soon as the future does, when `done` is dropped
    let spawned = thread::Builder::new()
        .name("usbguard-timeout".to_owned())
        .spawn(move || {
            if waiting.recv_timeout(limit) == Err(RecvTimeoutError::Timeout) {
                // why: nobody listens once the future is done
                late.send(()).ok();
            }
        });
    if let Err(error) = spawned {
        log::warn!("cannot start a timer, so waiting without one: {error}");
        return Some(future.await);
    }
    futures_util::pin_mut!(future);
    let out = match future::select(future, timer).await {
        Either::Left((value, _)) => Some(value),
        Either::Right(_) => None,
    };
    drop(done);
    out
}

enum Wake {
    Request(Option<Request>),
    Watcher(tray::Watch),
    Notification(notify::Signal),
    Screen(screen::Screen),
}

/// What the background task keeps up: the tray item, the notifier and where events go.
struct Services {
    conn: Connection,
    app_id: String,
    tray: Option<tray::Tray>,
    notifier: notify::Notifier,
    /// The app runs in the Flatpak, where the Background portal takes its status message.
    sandboxed: bool,
    events: std::sync::Arc<dyn Fn(Event) + Send + Sync>,
}

impl Services {
    /// Acts on `request`; a tray put up now gives the stream of its watcher, to follow too.
    async fn handle(&mut self, request: Request) -> Option<BoxStream<'static, Wake>> {
        match request {
            Request::PutUpTray => {
                if self.tray.is_some() {
                    return None;
                }
                let events = std::sync::Arc::clone(&self.events);
                let (tray, watcher) = put_up_tray(&self.conn, &self.app_id, events).await;
                self.tray = tray;
                if let Some(tray) = &mut self.tray {
                    tray.watched(tray::Watch::Owner(true)).await;
                }
                return Some(watcher.map(Wake::Watcher).boxed());
            }
            Request::Tray(look, menu) => {
                if let Some(tray) = &self.tray {
                    tray.update(look, menu).await;
                }
            }
            Request::Notify(key, note) => self.notifier.notify(&key, &note).await,
            Request::Close(key) => self.notifier.close(&key).await,
            Request::Status(message) => {
                if self.sandboxed
                    && let Err(error) = status::set(&self.conn, &message).await
                {
                    log::info!("cannot set the background status: {error}");
                }
            }
        }
        None
    }

    async fn wake(&mut self, wake: Wake) {
        match wake {
            Wake::Request(_) => {}
            Wake::Watcher(change) => {
                if let Some(tray) = &mut self.tray {
                    tray.watched(change).await;
                }
            }
            Wake::Notification(signal) => {
                if let Some((key, action)) = self.notifier.heard(signal).await {
                    (self.events)(Event::NotificationAction { key, action });
                }
            }
            Wake::Screen(screen::Screen::Locked(locked)) => {
                (self.events)(Event::ScreenLocked(locked));
            }
            Wake::Screen(screen::Screen::Available(available)) => {
                (self.events)(Event::ScreenLockAvailable(available));
            }
        }
    }
}

/// Serves the tray item on `conn` and follows its watcher; no item when it cannot be served.
async fn put_up_tray(
    conn: &Connection,
    app_id: &str,
    events: std::sync::Arc<dyn Fn(Event) + Send + Sync>,
) -> (Option<tray::Tray>, BoxStream<'static, tray::Watch>) {
    let tray = match tray::Tray::serve(conn, app_id, move |event| events(event)).await {
        Ok(tray) => tray,
        Err(error) => {
            log::warn!("cannot put up the tray item: {error}");
            return (None, stream::pending().boxed());
        }
    };
    let watcher = match tray::watcher(conn).await {
        Ok(owners) => owners,
        Err(error) => {
            log::warn!("cannot follow the tray: {error}");
            stream::pending().boxed()
        }
    };
    (Some(tray), watcher)
}

/// Puts up the tray item (when `tray`), the notifier and the signal streams on `conn`.
async fn start(
    conn: &Connection,
    gate: Option<instance::Gate>,
    app_id: &str,
    tray: bool,
    events: impl Fn(Event) + Send + Sync + 'static,
) -> (Services, BoxStream<'static, Wake>) {
    let sandboxed = sandboxed();
    let events: std::sync::Arc<dyn Fn(Event) + Send + Sync> = std::sync::Arc::new(events);
    if let Some(gate) = gate {
        // the interface is already served; what a second launch asked for so far is reported now
        gate.open(&events);
    }
    let (mut tray, watcher) = if tray {
        put_up_tray(conn, app_id, std::sync::Arc::clone(&events)).await
    } else {
        (None, stream::pending().boxed())
    };
    let notifier = notify::Notifier::new(conn.clone(), sandboxed, app_id).await;
    let notes = notifier.signals().await;
    // why: logind is on the system bus, which the Flatpak does not reach (ADR 0005)
    let system = if sandboxed {
        None
    } else {
        Connection::system().await.ok()
    };
    let current = std::env::var("XDG_CURRENT_DESKTOP").ok();
    let screen = screen::follow(conn, system.as_ref(), sandboxed, current.as_deref()).await;
    let signals: BoxStream<'static, Wake> = stream::select(
        stream::select(watcher.map(Wake::Watcher), notes.map(Wake::Notification)),
        screen.map(Wake::Screen),
    )
    .boxed();
    if let Some(tray) = &mut tray {
        tray.watched(tray::Watch::Owner(true)).await;
    }
    (
        Services {
            conn: conn.clone(),
            app_id: app_id.to_owned(),
            tray,
            notifier,
            sandboxed,
            events,
        },
        signals,
    )
}

async fn run(
    owner: Option<instance::Owner>,
    app_id: &str,
    tray: bool,
    mut requests: futures_channel::mpsc::UnboundedReceiver<Request>,
    events: impl Fn(Event) + Send + Sync + 'static,
) {
    let (conn, gate) = match owner {
        Some(owner) => (owner.conn, Some(owner.gate)),
        None => match Connection::session().await {
            Ok(conn) => (conn, None),
            Err(error) => {
                log::warn!("no session bus, so no tray or notifications: {error}");
                events(Event::ScreenLockAvailable(false));
                // keep taking requests so senders never fail, and do nothing with them
                while requests.next().await.is_some() {}
                return;
            }
        },
    };
    let (mut services, mut signals) = start(&conn, gate, app_id, tray, events).await;
    loop {
        let wake = match future::select(requests.next(), signals.next()).await {
            Either::Left((request, _)) => Wake::Request(request),
            Either::Right((Some(wake), _)) => wake,
            // every signal stream ended: only requests are left
            Either::Right((None, _)) => {
                signals = stream::pending().boxed();
                continue;
            }
        };
        match wake {
            Wake::Request(None) => return,
            Wake::Request(Some(request)) => {
                if let Some(watcher) = services.handle(request).await {
                    signals = stream::select(signals, watcher).boxed();
                }
            }
            other => services.wake(other).await,
        }
    }
}
