//! The Helper's state (ADR 0025) as the session follows it: `ReadState` once at start, again on
//! each `StateChanged` and whenever the session asks, and the bookkeeping calls `Settle` and
//! `SetActivePreset`. It runs on a thread of its own, so nothing waits on the bus but it.

use std::cell::OnceCell;
use std::future::Future;
use std::pin::Pin;

use futures_channel::mpsc::UnboundedReceiver;
use futures_util::future::{self, Either};
use futures_util::{Stream, StreamExt};
use usbguard_gui_core::daemon::Error;
use usbguard_gui_core::protect::{
    HelperState, read_state, set_active_preset_through, settle_through, state_changes,
};
use zbus::Connection;

/// The Helper's signal, one item each time.
pub type Changes = Pin<Box<dyn Stream<Item = ()> + Send>>;

/// The Helper as the session reaches it. [`SystemHelper`] is the real one.
pub trait HelperLink: Send + 'static {
    /// `ReadState`.
    fn read(&self) -> impl Future<Output = Result<HelperState, Error>>;
    /// `Settle`: forget the ended hold.
    fn settle(&self) -> impl Future<Output = Result<(), Error>>;
    /// `SetActivePreset`.
    fn set_active_preset(&self, id: &str) -> impl Future<Output = Result<(), Error>>;
    /// The `StateChanged` signals. Does not start the Helper.
    fn changes(&self) -> impl Future<Output = Result<Changes, Error>>;
}

/// The Helper on the system bus, connected on first use.
#[derive(Default)]
pub struct SystemHelper {
    conn: OnceCell<Option<Connection>>,
}

impl SystemHelper {
    async fn conn(&self) -> Result<&Connection, Error> {
        if self.conn.get().is_none() {
            let conn = match Connection::system().await {
                Ok(conn) => Some(conn),
                Err(error) => {
                    log::warn!("no system bus for the helper: {error}");
                    None
                }
            };
            // why: it was empty just above, on the one thread that uses it
            let _ = self.conn.set(conn);
        }
        self.conn
            .get()
            .and_then(Option::as_ref)
            .ok_or_else(|| Error::Other("no system bus".to_owned()))
    }
}

impl HelperLink for SystemHelper {
    async fn read(&self) -> Result<HelperState, Error> {
        read_state(self.conn().await?).await
    }

    async fn settle(&self) -> Result<(), Error> {
        settle_through(self.conn().await?).await
    }

    async fn set_active_preset(&self, id: &str) -> Result<(), Error> {
        set_active_preset_through(self.conn().await?, id).await
    }

    async fn changes(&self) -> Result<Changes, Error> {
        let changes = state_changes(self.conn().await?).await?;
        Ok(Box::pin(changes))
    }
}

/// What the session asks of the Helper.
pub enum Ask {
    /// Read its state again.
    Read,
    /// Forget the ended hold: what Paused let in was dealt with.
    Settle,
    /// Make this saved preset the active one; the Helper checks that it equals the live policy.
    SetActivePreset(String),
}

/// Follows `link` until `asks` ends: `deliver` gets each state read, `None` when no Helper
/// answers `ReadState` (not installed, too old, or polkit refuses this session).
pub fn follow(
    link: &impl HelperLink,
    mut asks: UnboundedReceiver<Ask>,
    deliver: impl Fn(Option<HelperState>),
) {
    futures_executor::block_on(async {
        let mut changes: Changes = match link.changes().await {
            Ok(changes) => changes,
            Err(error) => {
                log::warn!("the helper's changes cannot be followed: {error}");
                Box::pin(futures_util::stream::pending())
            }
        };
        deliver(read(link).await);
        loop {
            let first = match future::select(asks.next(), changes.next()).await {
                Either::Left((None, _)) => return,
                Either::Left((Some(ask), _)) => Some(ask),
                Either::Right((Some(()), _)) => None,
                Either::Right((None, _)) => {
                    // the bus went away: only the session's own asks are left
                    changes = Box::pin(futures_util::stream::pending());
                    continue;
                }
            };
            // asks that came meanwhile go with this one: one read after them all
            let mut more = Vec::new();
            while let Ok(ask) = asks.try_recv() {
                more.push(ask);
            }
            for ask in first.into_iter().chain(more) {
                run(link, ask).await;
            }
            deliver(read(link).await);
        }
    });
}

async fn run(link: &impl HelperLink, ask: Ask) {
    let (what, result) = match ask {
        Ask::Read => return,
        Ask::Settle => ("settle", link.settle().await),
        Ask::SetActivePreset(id) => ("set the active preset", link.set_active_preset(&id).await),
    };
    if let Err(error) = result {
        log::warn!("the helper did not {what}: {error}");
    }
}

async fn read(link: &impl HelperLink) -> Option<HelperState> {
    match link.read().await {
        Ok(state) => Some(state),
        Err(error) => {
            log::info!("no state from the helper: {error}");
            None
        }
    }
}
