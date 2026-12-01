//! One app per session (#15): the first run owns the app id on the session bus; a second asks it
//! to show its window, passing on the activation token its launcher gave it (so Wayland lets the
//! window come to the front), and exits. The Flatpak may own its own id without a permission
//! (ADR 0005).

use std::collections::HashMap;
use std::sync::Arc;

use zbus::fdo::{RequestNameFlags, RequestNameReply};
use zbus::proxy::MethodFlags;
use zbus::{Connection, Variant, interface};

use super::Event;
use crate::about;
use crate::daemon::call_on;

/// Where the running app answers `org.freedesktop.Application`.
pub const OBJECT_PATH: &str = "/dev/marcosfarias/UsbguardGui";

/// What [`claim`] found.
pub enum Claim {
    /// This is the first: keep the connection, which owns the name, and serve on it.
    First(Connection),
    /// Another app was running and was asked to show its window.
    Raised,
    /// No session bus: run without a single-instance guard.
    Alone,
}

/// Claims the app id on the session bus, or hands `token` to the app that holds it.
#[must_use]
pub fn claim(token: Option<&str>) -> Claim {
    futures_executor::block_on(async {
        let Ok(conn) = Connection::session().await else {
            return Claim::Alone;
        };
        match conn
            .request_name_with_flags(about::APP_ID, RequestNameFlags::DO_NOT_QUEUE)
            .await
        {
            Ok(RequestNameReply::PrimaryOwner | RequestNameReply::AlreadyOwner) => {
                Claim::First(conn)
            }
            // zbus reports a name someone else holds as NameTaken rather than as the Exists reply
            Ok(RequestNameReply::Exists | RequestNameReply::InQueue)
            | Err(zbus::Error::NameTaken) => {
                let data: HashMap<&str, Variant<'_>> = token
                    .iter()
                    .map(|t| ("activation-token", Variant::from(*t)))
                    .collect();
                let asked: crate::daemon::Result<()> = call_on(
                    &conn,
                    about::APP_ID,
                    OBJECT_PATH,
                    "org.freedesktop.Application",
                    "Activate",
                    MethodFlags::empty(),
                    &(data,),
                )
                .await;
                match asked {
                    Ok(()) => Claim::Raised,
                    // the other app did not answer: run anyway rather than not at all
                    Err(_) => Claim::Alone,
                }
            }
            Err(_) => Claim::Alone,
        }
    })
}

/// `org.freedesktop.Application` on the first app, reporting [`Event::Raise`].
pub struct Application {
    pub report: Arc<dyn Fn(Event) + Send + Sync>,
}

fn token(data: &HashMap<String, Variant<'_>>) -> String {
    data.get("activation-token")
        .and_then(|v| String::try_from(v.clone()).ok())
        .unwrap_or_default()
}

// why: zbus's interface macro reads each argument off the wire into an owned value
#[allow(clippy::needless_pass_by_value)]
#[interface(name = "org.freedesktop.Application")]
impl Application {
    fn activate(&self, platform_data: HashMap<String, Variant<'_>>) {
        (self.report)(Event::Raise(token(&platform_data)));
    }

    fn open(&self, uris: Vec<String>, platform_data: HashMap<String, Variant<'_>>) {
        log::debug!("asked to open {} files; it opens none", uris.len());
        (self.report)(Event::Raise(token(&platform_data)));
    }

    fn activate_action(
        &self,
        action_name: String,
        parameter: Vec<Variant<'_>>,
        platform_data: HashMap<String, Variant<'_>>,
    ) {
        log::debug!(
            "asked for action {action_name} ({} parameters)",
            parameter.len()
        );
        (self.report)(Event::Raise(token(&platform_data)));
    }
}
