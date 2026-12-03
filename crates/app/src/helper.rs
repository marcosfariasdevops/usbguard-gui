//! The Helper's state (ADR 0025) as the app follows it: what `ReadState` answers, read once at start,
//! again on each `StateChanged` and whenever the app asks ([`ask`]), and handed to whoever
//! [`start`] was given; and the Helper's bookkeeping calls (`Settle`, `SetActivePreset`). All of it
//! runs on threads of its own, so the GUI thread never waits on D-Bus.

use std::sync::Mutex;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;

use usbguard_gui_core::protect::{
    HelperState, read_state, set_active_preset_through, settle_through, state_changes,
};

/// What the app asks of the Helper.
pub enum Ask {
    /// Read its state again.
    Read,
    /// Forget the ended hold: what Paused let in was dealt with.
    Settle,
    /// Make this saved preset the active one; the Helper checks that it equals the live policy.
    SetActivePreset(String),
}

static ASKS: Mutex<Option<Sender<Ask>>> = Mutex::new(None);

/// The drafts made from the live policy (Save live as), which become the active preset once they
/// are saved: the Helper names only a saved preset.
static ADOPT: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// The draft `id`, made from the live policy, is to be the active preset once it is saved.
pub fn adopt_when_saved(id: String) {
    // why: nothing panics while holding the lock, so it is never poisoned; if it were, the data is still plain
    ADOPT
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .push(id);
}

/// The draft `old` was saved as `new`: a draft of [`adopt_when_saved`] is named to the Helper,
/// which makes it active only if it still equals the live policy.
pub fn saved(old: &str, new: &str) {
    let mut adopt = ADOPT
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let before = adopt.len();
    adopt.retain(|id| id != old);
    if adopt.len() != before {
        drop(adopt);
        ask(Ask::SetActivePreset(new.to_owned()));
    }
}

/// Asks the Helper, on the thread [`start`] started; nothing before that.
pub fn ask(what: Ask) {
    // why: nothing panics while holding the lock, so it is never poisoned; if it were, the data is still plain
    let asks = ASKS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(asks) = asks.as_ref() {
        // why: a failed send means the thread has ended, and there is nobody left to ask
        asks.send(what).ok();
    }
}

/// Starts following the Helper: `deliver` gets each state read, `None` when there is no Helper
/// that answers `ReadState` (not installed, too old, or polkit refuses this session).
pub fn start(deliver: impl Fn(Option<HelperState>) + Send + 'static) {
    let (asks, receiver) = channel();
    *ASKS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(asks.clone());
    let spawned = thread::Builder::new()
        .name("usbguard-helper-state".to_owned())
        .spawn(move || serve(&receiver, &asks, &deliver));
    if let Err(error) = spawned {
        log::error!("cannot start the helper state thread: {error}");
    }
}

/// Answers the asks one at a time, reading the state after each, until the app ends.
fn serve(asks: &Receiver<Ask>, again: &Sender<Ask>, deliver: &impl Fn(Option<HelperState>)) {
    let conn = match futures_executor::block_on(zbus::Connection::system()) {
        Ok(conn) => conn,
        Err(error) => {
            log::warn!("no system bus for the helper: {error}");
            deliver(None);
            return;
        }
    };
    follow(&conn, again.clone());
    deliver(read(&conn));
    while let Ok(first) = asks.recv() {
        // asks that came meanwhile go with this one: one read after them all
        for ask in std::iter::once(first).chain(asks.try_iter()) {
            let (what, result) = match ask {
                Ask::Read => continue,
                Ask::Settle => ("settle", futures_executor::block_on(settle_through(&conn))),
                Ask::SetActivePreset(id) => (
                    "set the active preset",
                    futures_executor::block_on(set_active_preset_through(&conn, &id)),
                ),
            };
            if let Err(error) = result {
                log::warn!("the helper did not {what}: {error}");
            }
        }
        deliver(read(&conn));
    }
}

/// Turns each `StateChanged` into a read, on a thread of its own.
fn follow(conn: &zbus::Connection, asks: Sender<Ask>) {
    let conn = conn.clone();
    let spawned = thread::Builder::new()
        .name("usbguard-helper-signal".to_owned())
        .spawn(move || {
            let changes = match futures_executor::block_on(state_changes(&conn)) {
                Ok(changes) => changes,
                Err(error) => {
                    log::warn!("the helper's changes cannot be followed: {error}");
                    return;
                }
            };
            for () in futures_executor::block_on_stream(Box::pin(changes)) {
                if asks.send(Ask::Read).is_err() {
                    return;
                }
            }
        });
    if let Err(error) = spawned {
        log::error!("cannot start the helper signal thread: {error}");
    }
}

fn read(conn: &zbus::Connection) -> Option<HelperState> {
    match futures_executor::block_on(read_state(conn)) {
        Ok(state) => Some(state),
        Err(error) => {
            log::info!("no state from the helper: {error}");
            None
        }
    }
}
