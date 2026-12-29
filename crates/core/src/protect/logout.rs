//! Bind a pause to the desktop session of the authenticated system-bus caller.

use zbus::{Connection, OwnedObjectPath, Proxy, fdo, names::BusName};

use crate::daemon::{Error, Result, wire};

const LOGIN: &str = "org.freedesktop.login1";
const MANAGER: &str = "org.freedesktop.login1.Manager";
const SESSION: &str = "org.freedesktop.login1.Session";

async fn session<'a>(conn: &Connection, path: &'a str) -> Result<Proxy<'a>> {
    wire(Proxy::new(conn, LOGIN, path, SESSION).await)
}

fn unavailable() -> Error {
    Error::Refused("there is no active local desktop session to end the pause".to_owned())
}

/// The session's object path and creation time, obtained from the caller's bus credentials.
///
/// # Errors
/// The caller must belong to an active, local graphical logind session.
pub async fn logout_session(conn: &Connection, sender: &str) -> Result<String> {
    let bus = wire(fdo::DBusProxy::new(conn).await)?;
    let sender = BusName::try_from(sender).map_err(|_| unavailable())?;
    let pid = wire(bus.get_connection_unix_process_id(sender.clone()).await)?;
    let uid = wire(bus.get_connection_unix_user(sender).await)?;
    let login = wire(Proxy::new(conn, LOGIN, "/org/freedesktop/login1", MANAGER).await)?;
    let path = login
        .call::<_, _, OwnedObjectPath>("GetSessionByPID", &(pid,))
        .await;
    if let Ok(path) = path {
        return active_session(conn, &path, uid)
            .await?
            .ok_or_else(unavailable);
    }
    // Launchers can start the app under the user manager, outside the session scope.
    // In that case require a unique active graphical session for the bus caller's UID.
    let sessions: Vec<(String, u32, String, String, OwnedObjectPath)> =
        wire(login.call("ListSessions", &()).await)?;
    let mut found = None;
    for (_, owner, _, _, path) in sessions {
        if owner == uid
            && let Some(identity) = active_session(conn, &path, uid).await?
        {
            if found.is_some() {
                return Err(unavailable());
            }
            found = Some(identity);
        }
    }
    found.ok_or_else(unavailable)
}

async fn active_session(
    conn: &Connection,
    path: &OwnedObjectPath,
    uid: u32,
) -> Result<Option<String>> {
    let session = session(conn, path.as_str()).await?;
    let (owner, _): (u32, OwnedObjectPath) = wire(session.get_property("User").await)?;
    let active: bool = wire(session.get_property("Active").await)?;
    let remote: bool = wire(session.get_property("Remote").await)?;
    let kind: String = wire(session.get_property("Type").await)?;
    if owner != uid || !active || remote || !matches!(kind.as_str(), "x11" | "wayland") {
        return Ok(None);
    }
    let stamp: u64 = wire(session.get_property("TimestampMonotonic").await)?;
    Ok(Some(format!("{path}:{stamp}")))
}

/// Whether the same session still exists. Switching seats or users leaves a session alive.
pub async fn session_alive(conn: &Connection, identity: &str) -> bool {
    let Some((path, expected)) = identity.rsplit_once(':') else {
        return false;
    };
    let Ok(session) = session(conn, path).await else {
        return false;
    };
    let stamp = session.get_property::<u64>("TimestampMonotonic").await;
    let state = session.get_property::<String>("State").await;
    matches!((stamp, expected.parse::<u64>()), (Ok(found), Ok(expected)) if found == expected)
        && matches!(state.as_deref(), Ok("active" | "online"))
}
