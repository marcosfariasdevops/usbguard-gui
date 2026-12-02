//! Whether the screen is locked: `org.freedesktop.ScreenSaver` natively, the Inhibit portal's
//! monitor in the Flatpak (ADR 0005). A desktop that offers neither never reports a lock.

use std::collections::HashMap;

use futures_util::StreamExt;
use futures_util::future;
use futures_util::stream::{self, BoxStream};
use zbus::proxy::MethodFlags;
use zbus::{Connection, MatchRule, OwnedObjectPath, Variant};

use super::owner;
use crate::daemon::call_on;

const SCREENSAVER: &str = "org.freedesktop.ScreenSaver";
const SCREENSAVER_PATH: &str = "/org/freedesktop/ScreenSaver";
const PORTAL: &str = "org.freedesktop.portal.Desktop";
const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";
const INHIBIT: &str = "org.freedesktop.portal.Inhibit";

/// Reads the portal monitor's state: its `screensaver-active` entry.
#[must_use]
pub fn portal_locked(state: &HashMap<String, Variant<'_>>) -> Option<bool> {
    state
        .get("screensaver-active")
        .and_then(|v| bool::try_from(v).ok())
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

async fn native(conn: &Connection) -> zbus::Result<BoxStream<'static, bool>> {
    // only the screen saver's own signals: another session process cannot fake a lock change
    let changes = owner::follow(conn, SCREENSAVER, native_rule()?).await?;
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
    let first = stream::iter(now.ok());
    let later = changes.filter_map(|guarded| {
        future::ready(
            guarded
                .signal()
                .and_then(|m| m.body().deserialize::<bool>().ok()),
        )
    });
    Ok(first.chain(later).boxed())
}

async fn portal(conn: &Connection) -> zbus::Result<BoxStream<'static, bool>> {
    let rule = owner::rule(PORTAL, INHIBIT, Some("StateChanged"))?;
    let changes = owner::follow(conn, PORTAL, rule).await?;
    let options = HashMap::from([("handle_token", Variant::from("usbguard_gui_screen"))]);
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
    created.map_err(|e| zbus::Error::Failure(e.to_string()))?;
    Ok(changes
        .filter_map(|guarded| async move {
            let message = guarded.signal()?;
            let body = message.body();
            let (_session, state) = body
                .deserialize::<(OwnedObjectPath, HashMap<String, Variant<'_>>)>()
                .ok()?;
            portal_locked(&state)
        })
        .boxed())
}
