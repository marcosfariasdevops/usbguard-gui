//! Whether the screen is locked: `org.freedesktop.ScreenSaver` natively, the Inhibit portal's
//! monitor in the Flatpak (ADR 0005). A desktop that offers neither never reports a lock.

use std::collections::HashMap;

use futures_util::StreamExt;
use futures_util::stream::{self, BoxStream};
use zbus::proxy::MethodFlags;
use zbus::{Connection, MatchRule, Message, OwnedObjectPath, Proxy, Variant};

use super::owner::{self, Guarded};
use crate::daemon::call_on;

const SCREENSAVER: &str = "org.freedesktop.ScreenSaver";
const SCREENSAVER_PATH: &str = "/org/freedesktop/ScreenSaver";
const PORTAL: &str = "org.freedesktop.portal.Desktop";
const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";
const INHIBIT: &str = "org.freedesktop.portal.Inhibit";

/// The `session-state` of a session that is asked whether it may end.
const QUERY_END: u32 = 2;

/// What the portal monitor's state says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PortalState {
    /// Whether the screen is locked (`screensaver-active`), when the state says.
    pub locked: Option<bool>,
    /// The session asks whether it may end (`session-state` is query end) and waits for an answer.
    pub query_end: bool,
}

/// Reads the portal monitor's state.
#[must_use]
pub fn portal_state(state: &HashMap<String, Variant<'_>>) -> PortalState {
    PortalState {
        locked: state
            .get("screensaver-active")
            .and_then(|v| bool::try_from(v).ok()),
        query_end: state
            .get("session-state")
            .and_then(|v| u32::try_from(v).ok())
            == Some(QUERY_END),
    }
}

/// The lock state now, then each change.
pub async fn follow(conn: &Connection, sandboxed: bool) -> BoxStream<'static, bool> {
    let followed = if sandboxed {
        portal(conn).await
    } else {
        native(conn).await
    };
    followed.unwrap_or_else(|error| {
        log::info!("the screen lock cannot be followed: {error}");
        stream::pending().boxed()
    })
}

/// The rule for `org.freedesktop.ScreenSaver`'s lock changes.
pub(super) fn native_rule() -> zbus::Result<MatchRule<'static>> {
    owner::rule(SCREENSAVER, SCREENSAVER, Some("ActiveChanged"))
}

/// Whether the screen saver running now says the screen is locked.
async fn active(conn: &Connection) -> Option<bool> {
    let now: crate::daemon::Result<bool> = call_on(
        conn,
        SCREENSAVER,
        SCREENSAVER_PATH,
        SCREENSAVER,
        "GetActive",
        MethodFlags::NO_AUTO_START,
        &(),
    )
    .await;
    now.ok()
}

async fn native(conn: &Connection) -> zbus::Result<BoxStream<'static, bool>> {
    // only the screen saver's own signals: another session process cannot fake a lock change
    let changes = owner::follow(conn, SCREENSAVER, native_rule()?).await?;
    let first = stream::iter(active(conn).await);
    let conn = conn.clone();
    let later = changes.filter_map(move |guarded| {
        let conn = conn.clone();
        async move {
            match guarded {
                Guarded::Signal(message) => message.body().deserialize::<bool>().ok(),
                // a screen saver that came says nothing of the state it starts in: it is asked
                Guarded::Owner(true) => active(&conn).await,
                Guarded::Owner(false) => None,
            }
        }
    });
    Ok(first.chain(later).boxed())
}

/// The token the monitor's session is made with: the last part of its handle.
const SESSION_TOKEN: &str = "usbguard_gui_monitor";

/// The handle of the session a portal request with `token` as its `session_handle_token` makes
/// for the connection `unique`, as the portal builds it: the unique name without its colon and
/// with its dots as underscores, then the token.
#[must_use]
pub fn session_handle(unique: &str, token: &str) -> String {
    let sender = unique.trim_start_matches(':').replace('.', "_");
    format!("{PORTAL_PATH}/session/{sender}/{token}")
}

async fn portal(conn: &Connection) -> zbus::Result<BoxStream<'static, bool>> {
    let unique = conn
        .unique_name()
        .ok_or_else(|| zbus::Error::Failure("the connection has no name".to_owned()))?;
    portal_as(conn, unique.as_str()).await
}

/// The portal's monitor for the connection the bus knows as `unique`.
pub(super) async fn portal_as(
    conn: &Connection,
    unique: &str,
) -> zbus::Result<BoxStream<'static, bool>> {
    let handle = session_handle(unique, SESSION_TOKEN);
    // only the portal's own signals: another session process cannot fake a lock change
    let rule = owner::rule(PORTAL, INHIBIT, Some("StateChanged"))?;
    let changes = owner::follow(conn, PORTAL, rule).await?;
    create_monitor(conn).await?;
    let conn = conn.clone();
    Ok(changes
        .filter_map(move |guarded| {
            let conn = conn.clone();
            let handle = handle.clone();
            async move {
                match guarded {
                    Guarded::Signal(message) => monitored(&conn, &handle, &message).await,
                    Guarded::Owner(true) => {
                        // a portal that came knows no session of the one before: the monitor is
                        // made again, under the same token and so the same handle
                        if let Err(error) = create_monitor(&conn).await {
                            log::warn!("cannot follow the screen lock again: {error}");
                        }
                        None
                    }
                    Guarded::Owner(false) => None,
                }
            }
        })
        .boxed())
}

/// Asks the portal for the session monitor, whose handle ends in [`SESSION_TOKEN`].
async fn create_monitor(conn: &Connection) -> zbus::Result<()> {
    let options = HashMap::from([
        ("handle_token", Variant::from("usbguard_gui_screen")),
        ("session_handle_token", Variant::from(SESSION_TOKEN)),
    ]);
    let created: crate::daemon::Result<OwnedObjectPath> = call_on(
        conn,
        PORTAL,
        PORTAL_PATH,
        INHIBIT,
        "CreateMonitor",
        MethodFlags::empty(),
        &("", options),
    )
    .await;
    created
        .map(|_request| ())
        .map_err(|e| zbus::Error::Failure(e.to_string()))
}

/// Takes in a `StateChanged` of the monitor `handle`: the lock state it tells. A session that is
/// asked whether it may end is answered at once, as the portal waits for every monitor's answer
/// before a logout or a shutdown goes on. Ending Paused on the way out is the quit path's (ADR 0010).
async fn monitored(conn: &Connection, handle: &str, message: &Message) -> Option<bool> {
    let body = message.body();
    let (session, state) = body
        .deserialize::<(OwnedObjectPath, HashMap<String, Variant<'_>>)>()
        .ok()?;
    if session.as_str() != handle {
        return None;
    }
    let state = portal_state(&state);
    if state.query_end
        && let Err(error) = answer_query_end(conn, &session).await
    {
        log::warn!("cannot tell the portal the session may end: {error}");
    }
    state.locked
}

async fn answer_query_end(conn: &Connection, session: &OwnedObjectPath) -> zbus::Result<()> {
    // nothing comes back, so nothing is waited for
    Proxy::new(conn, PORTAL, PORTAL_PATH, INHIBIT)
        .await?
        .call_noreply("QueryEndResponse", &(session,))
        .await
}
