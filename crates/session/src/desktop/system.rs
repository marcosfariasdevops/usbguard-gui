//! The default implementation of every part: `usbguard_gui_core::desktop` on the session bus
//! (ADR 0008), the one the KDE frontend uses.
//!
//! All the parts share one connection, the one that claimed the app id, and one desktop thread,
//! which starts when the first part does; the status icon is put up once its part is started, so a
//! frontend that leaves it out gets none, and an app that takes over the background part puts it up
//! then. The background name has a connection of its own, which holds the name or its place in the
//! queue for as long as the app runs. What the thread hears goes to the part it is about,
//! and waits there until that part is started; a part that was dropped hears nothing.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::thread;

use usbguard_gui_core::desktop::{self as zbus_desktop, autostart, background, instance};
use zbus::Connection;

use super::{
    Action, Autostart, Background, BackgroundStatus, Claim, Desktop, Heard, Hold, Instance, Look,
    MenuItem, Note, Notifications, Report, ScreenLock, StatusIcon,
};
use crate::Identity;

/// Which part an event is for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    StatusIcon,
    Notifications,
    ScreenLock,
    Instance,
}

const KINDS: [Kind; 4] = [
    Kind::StatusIcon,
    Kind::Notifications,
    Kind::ScreenLock,
    Kind::Instance,
];

/// Where the events of one part go.
enum Route {
    /// The part is not started yet: what it hears waits.
    Waiting(Vec<Heard>),
    Open(Report),
    /// The part was dropped.
    Closed,
}

struct Shared {
    app_id: &'static str,
    /// The connection that claimed the app id, until the desktop thread takes it.
    owner: Option<instance::Owner>,
    desktop: Option<zbus_desktop::Desktop>,
    /// The tray item is up, or asked for.
    tray: bool,
    routes: [Route; 4],
}

type Link = Arc<Mutex<Shared>>;

fn lock(link: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    // why: nothing panics while holding the lock, so it is never poisoned; if it were, the data is still plain
    link.lock().unwrap_or_else(PoisonError::into_inner)
}

const fn index(kind: Kind) -> usize {
    match kind {
        Kind::StatusIcon => 0,
        Kind::Notifications => 1,
        Kind::ScreenLock => 2,
        Kind::Instance => 3,
    }
}

/// The part an event of the desktop thread is for, and what the session hears of it.
fn heard(event: zbus_desktop::Event) -> (Kind, Heard) {
    match event {
        zbus_desktop::Event::TrayAvailable(shown) => {
            (Kind::StatusIcon, Heard::StatusIconShown(shown))
        }
        zbus_desktop::Event::Activated => (Kind::StatusIcon, Heard::StatusIconClicked),
        zbus_desktop::Event::Triggered(key) => (Kind::StatusIcon, Heard::MenuChosen(key)),
        zbus_desktop::Event::NotificationAction { key, action } => (
            Kind::Notifications,
            Heard::NotificationAction { key, action },
        ),
        zbus_desktop::Event::ScreenLocked(locked) => {
            (Kind::ScreenLock, Heard::ScreenLocked(locked))
        }
        zbus_desktop::Event::ScreenLockAvailable(available) => {
            (Kind::ScreenLock, Heard::ScreenLockAvailable(available))
        }
        zbus_desktop::Event::Raise(token) => (
            Kind::Instance,
            Heard::Raise((!token.is_empty()).then_some(token)),
        ),
        zbus_desktop::Event::Action(action) => (Kind::Instance, Heard::Action(action)),
    }
}

/// Hands `event` to its part, or keeps it until the part starts.
fn route(link: &Weak<Mutex<Shared>>, event: zbus_desktop::Event) {
    let Some(link) = link.upgrade() else {
        return;
    };
    let (kind, heard) = heard(event);
    // reported under the lock, so an event cannot overtake one held before its part started
    match &mut lock(&link).routes[index(kind)] {
        Route::Waiting(kept) => kept.push(heard),
        Route::Open(report) => report(heard),
        Route::Closed => {}
    }
}

/// Opens the route of `kind` to `report`, which first hears what was held for it. Held events
/// are reported under the lock, so none that comes meanwhile overtakes them.
fn open(link: &Mutex<Shared>, kind: Kind, report: &Report) {
    let mut shared = lock(link);
    let route = &mut shared.routes[index(kind)];
    if let Route::Waiting(kept) = std::mem::replace(route, Route::Open(Arc::clone(report))) {
        for heard in kept {
            report(heard);
        }
    }
}

/// The desktop thread, started once, with the status icon once its part is started.
fn ensure_started(link: &Link) {
    let mut shared = lock(link);
    let tray = matches!(shared.routes[index(Kind::StatusIcon)], Route::Open(_));
    if let Some(desktop) = &shared.desktop {
        if tray && !shared.tray {
            desktop.put_up_tray();
            shared.tray = true;
        }
        return;
    }
    let owner = shared.owner.take();
    let weak = Arc::downgrade(link);
    let desktop = zbus_desktop::Desktop::start(owner, shared.app_id, tray, move |event| {
        route(&weak, event);
    });
    shared.desktop = Some(desktop);
    shared.tray = tray;
}

/// One part of the default desktop.
struct Part {
    link: Link,
    kind: Kind,
}

impl Part {
    fn start(&self, report: &Report) {
        open(&self.link, self.kind, report);
        ensure_started(&self.link);
    }

    fn with(&self, ask: impl FnOnce(&zbus_desktop::Desktop)) {
        if let Some(desktop) = &lock(&self.link).desktop {
            ask(desktop);
        }
    }
}

impl Drop for Part {
    fn drop(&mut self) {
        lock(&self.link).routes[index(self.kind)] = Route::Closed;
    }
}

impl StatusIcon for Part {
    fn start(&mut self, report: Report) {
        Part::start(self, &report);
    }

    fn show(&mut self, look: Look, menu: Vec<MenuItem>) {
        self.with(|desktop| desktop.tray(look, menu));
    }
}

impl Notifications for Part {
    fn start(&mut self, report: Report) {
        Part::start(self, &report);
    }

    fn show(&mut self, key: &str, note: Note) {
        self.with(|desktop| desktop.notify(key, note));
    }

    fn withdraw(&mut self, key: &str) {
        self.with(|desktop| desktop.close(key));
    }
}

impl ScreenLock for Part {
    fn start(&mut self, report: Report) {
        Part::start(self, &report);
    }
}

impl Instance for Part {
    fn claim(&mut self, token: Option<&str>, action: Option<Action>) -> Claim {
        let app_id = lock(&self.link).app_id;
        match instance::claim(app_id, token, action) {
            instance::Claim::First(owner) => {
                lock(&self.link).owner = Some(owner);
                Claim::First
            }
            instance::Claim::Raised => Claim::Raised,
            instance::Claim::Unanswered => Claim::Unanswered,
            instance::Claim::Alone => Claim::Alone,
        }
    }

    fn start(&mut self, report: Report) {
        Part::start(self, &report);
    }
}

/// The Background portal's status message, set from the desktop thread once a part started it;
/// natively there is none to set.
struct SystemStatus {
    link: Link,
}

impl BackgroundStatus for SystemStatus {
    fn show(&mut self, status: &str) {
        if let Some(desktop) = &lock(&self.link).desktop {
            desktop.status(status);
        }
    }
}

/// The background name on a connection of its own.
#[derive(Default)]
struct SystemBackground {
    /// The connection that holds the name, or its place in the queue until the name comes.
    held: Arc<Mutex<Option<Connection>>>,
    queued: Option<Box<background::Queued>>,
}

impl Background for SystemBackground {
    fn request(&mut self) -> Hold {
        match background::request() {
            background::Hold::Held(conn) => {
                *self.held.lock().unwrap_or_else(PoisonError::into_inner) = Some(conn);
                Hold::Held
            }
            background::Hold::Queued(queued) => {
                self.queued = Some(queued);
                Hold::Queued
            }
            background::Hold::Alone => Hold::Alone,
        }
    }

    fn start(&mut self, report: Report) {
        let Some(mut queued) = self.queued.take() else {
            return;
        };
        let held = Arc::clone(&self.held);
        let spawned = thread::Builder::new()
            .name("usbguard-background".to_owned())
            .spawn(move || {
                let acquired = futures_executor::block_on(queued.acquired());
                // kept, so the name stays this app's until it quits
                *held.lock().unwrap_or_else(PoisonError::into_inner) =
                    Some(queued.into_connection());
                if acquired {
                    report(Heard::BackgroundAcquired);
                }
            });
        if let Err(error) = spawned {
            log::warn!("cannot wait for the background name: {error}");
        }
    }
}

/// The XDG autostart entry, or the Background portal in the Flatpak.
struct SystemAutostart {
    app_id: &'static str,
    binary: &'static str,
}

impl Autostart for SystemAutostart {
    fn set(&self, on: bool) -> Result<(), String> {
        autostart::apply(self.app_id, self.binary, on)
    }
}

fn link(app_id: &'static str) -> Link {
    Arc::new(Mutex::new(Shared {
        app_id,
        owner: None,
        desktop: None,
        tray: false,
        routes: KINDS.map(|_| Route::Waiting(Vec::new())),
    }))
}

/// Every part of the desktop on the session bus, for the app `identity`.
#[must_use]
pub fn system(identity: &Identity) -> Desktop {
    let link = link(identity.app_id);
    let part = |kind| Part {
        link: Arc::clone(&link),
        kind,
    };
    Desktop {
        words: None,
        status_icon: Some(Box::new(part(Kind::StatusIcon))),
        notifications: Some(Box::new(part(Kind::Notifications))),
        screen_lock: Some(Box::new(part(Kind::ScreenLock))),
        autostart: Some(Arc::new(SystemAutostart {
            app_id: identity.app_id,
            binary: identity.binary,
        })),
        instance: Some(Box::new(part(Kind::Instance))),
        background: Some(Box::<SystemBackground>::default()),
        background_status: Some(Box::new(SystemStatus {
            link: Arc::clone(&link),
        })),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;
    use std::thread;

    use super::*;

    #[test]
    fn a_held_event_is_heard_before_any_that_comes_while_its_part_starts() {
        for _ in 0..50 {
            let link = link("org.example.App");
            let weak = Arc::downgrade(&link);
            route(&weak, zbus_desktop::Event::ScreenLocked(true));
            let (sent, heard) = channel();
            let report: Report = Arc::new(move |heard| sent.send(heard).unwrap());
            let later = thread::spawn(move || {
                for _ in 0..20 {
                    route(&weak, zbus_desktop::Event::ScreenLocked(false));
                }
            });
            open(&link, Kind::ScreenLock, &report);
            later.join().unwrap();
            drop(report);
            let heard: Vec<Heard> = heard.try_iter().collect();
            let first = heard.first().cloned();
            assert_eq!(first, Some(Heard::ScreenLocked(true)), "{heard:?}");
            assert_eq!(heard.len(), 21);
        }
    }

    #[test]
    fn a_dropped_part_hears_nothing() {
        let link = link("org.example.App");
        let weak = Arc::downgrade(&link);
        drop(Part {
            link: Arc::clone(&link),
            kind: Kind::StatusIcon,
        });
        route(&weak, zbus_desktop::Event::Activated);
        assert!(matches!(
            lock(&link).routes[index(Kind::StatusIcon)],
            Route::Closed
        ));
    }
}
