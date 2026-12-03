//! The background name (ADR 0024): one app per user session runs the background part (the status
//! icon, the notifications and reporting the screen lock), whatever frontends are installed. Each
//! asks for [`NAME`] on the session bus: the request queues, and neither replaces an owner nor
//! lets itself be replaced, so the bus gives the name to the next app in the queue when its owner
//! quits (`NameAcquired`). The name serves no object and nothing calls it.

use futures_util::StreamExt;
use zbus::fdo::{RequestNameFlags, RequestNameReply};
use zbus::message::Type as MessageType;
use zbus::{Connection, MatchRule, Message, MessageStream};

use super::owner::from_owner;

/// The one session-wide name, under the prefix no frontend owns.
pub const NAME: &str = "dev.marcosfarias.UsbguardGui.Background";

const BUS: &str = "org.freedesktop.DBus";
const BUS_PATH: &str = "/org/freedesktop/DBus";

/// What asking for the name found.
pub enum Hold {
    /// This app holds the name, on this connection, which must stay open for as long as it does.
    Held(Connection),
    /// Another app holds it; this one waits in the queue.
    Queued(Box<Queued>),
    /// No session bus, or the bus refused the request (a sandbox without the permission): there is
    /// no name to hold, and the app runs the background part as it did before there was one.
    Alone,
}

/// A place in the name's queue: the connection that holds it and the bus's `NameAcquired` for
/// the name, followed before the name was asked for so that none is missed.
pub struct Queued {
    conn: Connection,
    name: &'static str,
    acquired: MessageStream,
}

impl Queued {
    /// Waits until the bus gives this app the name; `false` when the connection ended first.
    pub async fn acquired(&mut self) -> bool {
        while let Some(message) = self.acquired.next().await {
            if let Ok(message) = message
                && names_acquired(&message, self.name)
            {
                return true;
            }
        }
        false
    }

    /// The connection, which holds the name once [`Queued::acquired`] said so.
    pub fn into_connection(self) -> Connection {
        self.conn
    }
}

/// Whether `message` is the bus's own `NameAcquired` for `name`: a process can send a signal
/// straight to this app's unique name, but cannot claim to be the bus.
fn names_acquired(message: &Message, name: &str) -> bool {
    if !from_owner(message, Some(BUS)) {
        return false;
    }
    let header = message.header();
    let is_acquired = header.interface().is_some_and(|i| i.as_str() == BUS)
        && header
            .member()
            .is_some_and(|m| m.as_str() == "NameAcquired");
    is_acquired
        && message
            .body()
            .deserialize::<String>()
            .is_ok_and(|acquired| acquired == name)
}

/// Asks for [`NAME`] on the session bus.
#[must_use]
pub fn request() -> Hold {
    futures_executor::block_on(async {
        match Connection::session().await {
            Ok(conn) => request_on(conn, NAME).await,
            Err(error) => {
                log::info!("no session bus, so no background name: {error}");
                Hold::Alone
            }
        }
    })
}

/// Asks for `name` on `conn`, queued, never replacing an owner nor letting itself be replaced.
pub async fn request_on(conn: Connection, name: &'static str) -> Hold {
    let rule = MatchRule::builder()
        .msg_type(MessageType::Signal)
        .sender(BUS)
        .path(BUS_PATH)
        .interface(BUS)
        .member("NameAcquired")
        .arg(0, name)
        .build();
    let acquired = match rule {
        Ok(rule) => MessageStream::for_match_rule(rule, &conn, None).await,
        Err(error) => Err(error),
    };
    let acquired = match acquired {
        Ok(acquired) => acquired,
        Err(error) => {
            log::warn!("cannot follow the background name: {error}");
            return Hold::Alone;
        }
    };
    match conn
        .request_name_with_flags(name, RequestNameFlags::empty())
        .await
    {
        Ok(RequestNameReply::PrimaryOwner | RequestNameReply::AlreadyOwner) => Hold::Held(conn),
        Ok(RequestNameReply::InQueue) => Hold::Queued(Box::new(Queued {
            conn,
            name,
            acquired,
        })),
        // not asked for: a request that does not queue
        Ok(RequestNameReply::Exists) | Err(zbus::Error::NameTaken) => {
            log::warn!("the background name was not queued for");
            Hold::Alone
        }
        Err(error) => {
            log::warn!("cannot ask for the background name: {error}");
            Hold::Alone
        }
    }
}

#[cfg(test)]
mod tests;
