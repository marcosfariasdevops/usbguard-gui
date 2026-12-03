//! The polkit check: who may ask the Helper (ADR 0007, 0015, 0019). One call,
//! `org.freedesktop.PolicyKit1.Authority.CheckAuthorization`, on a typed proxy of that one method.
//!
//! The proxy is ours rather than `zbus_polkit`'s (ADR 0028): that crate builds a
//! `system-bus-name` subject only from a message header, while the checks here take the caller's
//! name, and it would add itself and `static_assertions` to the Helper's tree. What the call sends
//! is what it sent before the proxy:
//!
//! - the subject is the caller's unique bus name (`system-bus-name`), and a caller the bus gave no
//!   name is refused without a call;
//! - the flags in the body are `AllowUserInteraction` (1) only for a check that may prompt, and
//!   none otherwise;
//! - the message carries neither `NO_AUTO_START` (polkitd is bus-activated, and a check that
//!   could not start it would refuse every caller) nor `ALLOW_INTERACTIVE_AUTH` (whether polkit
//!   prompts is the flag in the body).
//!
//! The proxy declares no property, so building it sends nothing.

use std::collections::HashMap;

use zbus::{Connection, proxy};

use super::{ACTION, Authority, Details};
use crate::daemon::{Result, from_zbus};

/// `AllowUserInteraction`, the one flag of `CheckAuthorization` the Helper sets.
const ALLOW_USER_INTERACTION: u32 = 1;

/// A `(sa{sv})` subject: its kind and its details.
type Subject<'a> = (&'a str, HashMap<&'a str, zbus::Variant<'a>>);

#[proxy(
    interface = "org.freedesktop.PolicyKit1.Authority",
    default_service = "org.freedesktop.PolicyKit1",
    default_path = "/org/freedesktop/PolicyKit1/Authority"
)]
trait PolkitAuthority {
    /// Returns `is_authorized`, `is_challenge` and the details of the result.
    fn check_authorization(
        &self,
        subject: &Subject<'_>,
        action_id: &str,
        details: &HashMap<&str, &str>,
        flags: u32,
        cancellation_id: &str,
    ) -> zbus::Result<(bool, bool, HashMap<String, String>)>;
}

/// polkit on the system bus, asked without letting it prompt unless a check says it may.
pub struct Polkit {
    conn: Connection,
}

impl Polkit {
    #[must_use]
    pub const fn new(conn: Connection) -> Self {
        Self { conn }
    }

    /// `CheckAuthorization` of `action` for `sender`, with `details`; may prompt when `interactive`.
    /// Returns whether the caller is authorized, and whether it could be after a prompt
    /// (`is_challenge`).
    async fn check(
        &self,
        sender: &str,
        action: &str,
        details: &HashMap<&str, &str>,
        interactive: bool,
    ) -> Result<(bool, bool)> {
        if sender.is_empty() {
            return Ok((false, false));
        }
        let subject = (
            "system-bus-name",
            HashMap::from([("name", zbus::Variant::from(sender))]),
        );
        let flags = if interactive {
            ALLOW_USER_INTERACTION
        } else {
            0
        };
        let authority = PolkitAuthorityProxy::new(&self.conn)
            .await
            .map_err(|e| from_zbus(&e))?;
        let (allowed, challenge, _details) = authority
            .check_authorization(&subject, action, details, flags, "")
            .await
            .map_err(|e| from_zbus(&e))?;
        Ok((allowed, challenge))
    }
}

impl Authority for Polkit {
    async fn allows(&self, sender: &str) -> Result<bool> {
        let (allowed, _) = self.check(sender, ACTION, &HashMap::new(), false).await?;
        Ok(allowed)
    }

    async fn may(&self, sender: &str, action: &'static str) -> Result<bool> {
        let (allowed, challenge) = self.check(sender, action, &HashMap::new(), false).await?;
        Ok(allowed || challenge)
    }

    async fn authorizes(&self, sender: &str, details: &Details, interactive: bool) -> Result<bool> {
        let pairs = details
            .pairs
            .iter()
            .map(|(key, value)| (*key, value.as_str()))
            .collect();
        let (allowed, _) = self
            .check(sender, details.action, &pairs, interactive)
            .await?;
        Ok(allowed)
    }
}

#[cfg(test)]
#[path = "polkit_tests.rs"]
mod tests;
