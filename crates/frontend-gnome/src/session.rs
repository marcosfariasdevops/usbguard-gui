//! The GNOME frontend's side of the session (ADR 0024, ADR 0030): it starts the one [`Session`] and hands its events
//! to the window.
//!
//! The session runs every closure it has for the UI thread through the `GLib` main context
//! (`glib::MainContext::invoke`), so each event reaches [`dispatch`] on the main thread, in the order the session made
//! them. The session's handle, the window and the exit code the session ordered live on that thread alone.

use std::cell::RefCell;

use gtk::glib;
use gtk::prelude::*;
use usbguard_gui_session::{Event, Identity, Parts, Session, Started};

use crate::window::Window;

/// The GNOME frontend's app id and the name of its XDG directories (ADR 0024, ADR 0030).
pub const IDENTITY: Identity = Identity {
    app_id: "dev.marcosfarias.UsbguardGui.Gnome",
    // why: the binary is named like the package (ADR 0024)
    binary: env!("CARGO_PKG_NAME"),
    dir_name: "usbguard-gui-gnome",
};

/// What the main thread keeps of the session.
#[derive(Default)]
struct Hub {
    session: Option<Session>,
    window: Option<glib::WeakRef<Window>>,
    /// The code the session said to quit with.
    exit: Option<i32>,
}

thread_local! {
    static HUB: RefCell<Hub> = RefCell::new(Hub::default());
}

/// Starts the session with what start-up found, its events going to `window`.
pub fn start(started: Started, window: &Window) {
    HUB.with(|hub| hub.borrow_mut().window = Some(window.downgrade()));
    let session = Session::start(
        Parts::system(&IDENTITY, started),
        |job| glib::MainContext::default().invoke(job),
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

/// Keeps the code the session said to quit with, for `main`.
pub fn quit_with(code: i32) {
    HUB.with(|hub| hub.borrow_mut().exit = Some(code));
}

/// The code the session said to quit with, if it did.
pub fn exit_code() -> Option<i32> {
    HUB.with(|hub| hub.borrow().exit)
}

/// Stops the session's threads, as the app ends.
pub fn stop() {
    with(Session::stop);
}

/// Runs on the main thread: one event from the session.
fn dispatch(event: &Event) {
    let window = HUB.with(|hub| {
        hub.borrow()
            .window
            .as_ref()
            .and_then(glib::WeakRef::upgrade)
    });
    if let Some(window) = window {
        window.handle(event);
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
        assert_eq!(value("GNOME_APP_ID"), Some(IDENTITY.app_id));
        assert_eq!(
            value("NAME").map(|name| format!("{name}-gnome")).as_deref(),
            Some(IDENTITY.binary)
        );
        assert_eq!(
            value("NAME").map(|name| format!("{name}-gnome")).as_deref(),
            Some(IDENTITY.dir_name)
        );
    }
}
