//! The KDE frontend's side of the session (ADR 0024): it starts the one [`Session`] and hands its
//! events to the bridges that listen.
//!
//! The frontend's identity ([`IDENTITY`]) and what start-up found in `main` ([`keep`]: the
//! desktop's parts with the single instance claimed, and the launch) go to the session as it starts. The session runs every closure it has
//! for the UI thread through the queue of the object that started it ([`start`]); there each event
//! goes to every listener ([`listen`]). The listeners,
//! the session's handle and the last value of the events that are snapshots live on the UI thread
//! alone, so no lock and nothing shared between threads holds them. A bridge QML creates after a
//! snapshot was sent gets it as it starts listening; a rule listing reaches it as a whole list.

use std::cell::RefCell;

use cxx_qt::{CxxQtThread, Threading};
use usbguard_gui_session::desktop::Desktop;
use usbguard_gui_session::{Event, Identity, Launch, Parts, PresetsEvent, Rules, Session, Started};

/// The KDE frontend's app id and the name of its XDG directories (ADR 0024).
pub const IDENTITY: Identity = Identity {
    app_id: "dev.marcosfarias.UsbguardGui.Kde",
    // why: the binary is named like the package (ADR 0024)
    binary: env!("CARGO_PKG_NAME"),
    dir_name: "usbguard-gui-kde",
};

/// A bridge that takes the session's events.
type Listener = Box<dyn Fn(&Event)>;

/// What the UI thread keeps of the session.
#[derive(Default)]
struct Hub {
    session: Option<Session>,
    /// What start-up found, from `main` until the session starts.
    started: Option<Started>,
    listeners: Vec<Listener>,
    /// The last activity, Helper state, rule listing, presets, active preset and first-run page, for
    /// a listener that comes later.
    snapshots: Vec<Event>,
}

thread_local! {
    static HUB: RefCell<Hub> = RefCell::new(Hub::default());
}

/// Keeps what start-up found in `main`, for the session.
pub fn keep(started: Started) {
    HUB.with(|hub| hub.borrow_mut().started = Some(started));
}

/// Starts the session, once; every closure it has for the UI thread is queued on `object`'s.
pub fn start<T: Threading + 'static>(object: CxxQtThread<T>) {
    if HUB.with(|hub| hub.borrow().session.is_some()) {
        return;
    }
    let started = HUB
        .with(|hub| hub.borrow_mut().started.take())
        .unwrap_or_else(|| Started {
            desktop: Desktop::default(),
            launch: Launch::default(),
        });
    let session = Session::start(
        Parts::system(&IDENTITY, started),
        move |job| {
            // why: a failed queue means the object is gone, and with it the window
            object.queue(move |_| job()).ok();
        },
        |event| dispatch(&event),
    );
    HUB.with(|hub| hub.borrow_mut().session = Some(session));
}

/// Runs `command` on the session, once it is started.
pub fn with(command: impl FnOnce(&Session)) {
    let session = HUB.with(|hub| hub.borrow().session.clone());
    if let Some(session) = session {
        command(&session);
    }
}

/// Hands every event from now on to `listener`, on the UI thread, beginning with the snapshots
/// sent so far.
pub fn listen(listener: impl Fn(&Event) + 'static) {
    let snapshots = HUB.with(|hub| hub.borrow().snapshots.clone());
    for snapshot in &snapshots {
        listener(snapshot);
    }
    HUB.with(|hub| hub.borrow_mut().listeners.push(Box::new(listener)));
}

/// Runs on the UI thread: one event from the session.
fn dispatch(event: &Event) {
    HUB.with(|hub| {
        if let Some(snapshot) = snapshot(event) {
            let mut hub = hub.borrow_mut();
            hub.snapshots.retain(|kept| !replaces(&snapshot, kept));
            hub.snapshots.push(snapshot);
        }
        let hub = hub.borrow();
        for listener in &hub.listeners {
            listener(event);
        }
    });
}

/// Whether the snapshot `new` makes `kept` stale. A listing or a clear replaces every rules
/// snapshot; a failed listing only the failure before it, so a listener that comes later gets the
/// last rows and then why they were not listed again.
fn replaces(new: &Event, kept: &Event) -> bool {
    match (new, kept) {
        (Event::Rules(Rules::Failed(_)), Event::Rules(kept)) => matches!(kept, Rules::Failed(_)),
        (Event::Presets(new), Event::Presets(kept)) => {
            std::mem::discriminant(new) == std::mem::discriminant(kept)
        }
        _ => std::mem::discriminant(new) == std::mem::discriminant(kept),
    }
}

/// The event as a listener that comes later takes it, for the events that say what is.
fn snapshot(event: &Event) -> Option<Event> {
    match event {
        // a failed listing keeps the rows of the last one and says why they may be stale
        Event::Activity(_)
        | Event::Connection(_)
        | Event::Helper(_)
        | Event::Guide(_)
        | Event::Presets(PresetsEvent::Library(_) | PresetsEvent::Active(_))
        | Event::Settings(_)
        | Event::StatusIcon(_)
        | Event::ScreenLocked(_)
        | Event::Rules(Rules::Cleared | Rules::Failed(_)) => Some(event.clone()),
        // a listing that comes later replaces the rows it has, which may be none
        Event::Rules(Rules::Listed { lines, rows, .. }) => Some(Event::Rules(Rules::Listed {
            lines: lines.clone(),
            rows: rows.clone(),
            changes: None,
        })),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::IDENTITY;

    /// The identity the session starts with is the one packaging gives this frontend: its app id
    /// (whose desktop file and metainfo core's test checks) and its package's name as the binary.
    #[test]
    fn the_identity_is_the_packaging_one() {
        let env = include_str!("../../../packaging/package.env");
        let value = |key: &str| {
            env.lines()
                .find_map(|line| line.strip_prefix(key)?.strip_prefix('='))
                .map(|v| v.trim_matches('"'))
        };
        assert_eq!(value("KDE_APP_ID"), Some(IDENTITY.app_id));
        assert_eq!(
            value("NAME").map(|name| format!("{name}-kde")).as_deref(),
            Some(IDENTITY.binary)
        );
    }
}
