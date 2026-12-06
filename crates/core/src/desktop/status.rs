//! The Background portal's status message (ADR 0033): in the Flatpak, what the desktop shows for
//! an app that runs without a window (GNOME's Background Apps), here the protection state in the
//! session's words. The portal takes one line of at most [`LIMIT`] characters.

use std::collections::HashMap;

use zbus::{Connection, Variant};

use super::proxy::BackgroundProxy;
use crate::daemon::wire;

/// The most characters the portal takes (`SetStatus`: "Must not exceed 96 characters").
pub const LIMIT: usize = 96;

/// `message` as the portal takes it: its first line, cut to [`LIMIT`] characters with an ellipsis
/// in place of what is left out.
#[must_use]
pub fn line(message: &str) -> String {
    let first = message.lines().next().unwrap_or_default().trim();
    if first.chars().count() <= LIMIT {
        return first.to_owned();
    }
    let mut cut: String = first.chars().take(LIMIT - 1).collect();
    cut.push('…');
    cut
}

/// Sets the app's status message to `message` ([`line()`]).
///
/// # Errors
/// The portal's error: one older than version 2 of the interface has no `SetStatus`.
pub async fn set(conn: &Connection, message: &str) -> Result<(), String> {
    let options: HashMap<&str, Variant<'_>> =
        HashMap::from([("message", Variant::from(line(message)))]);
    let request = async {
        let portal = wire(BackgroundProxy::new(conn).await)?;
        wire(portal.set_status(&options).await)
    };
    request.await.map_err(|e| e.to_string())
}
