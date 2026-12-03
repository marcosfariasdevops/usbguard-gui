//! Notifications: `org.freedesktop.Notifications` natively, the Notification portal in the
//! Flatpak, behind one [`Notifier`]. Each notification has the app's own key, so a newer one about
//! the same thing replaces the older.
//!
//! The text comes from a device and is attacker-controlled (a stick can call itself anything), so
//! a server that reads markup in the body gets it escaped, and every string is plain text.

use std::collections::HashMap;

use futures_util::StreamExt;
use futures_util::future;
use futures_util::stream::{self, BoxStream};
use serde::Deserialize;
use zbus::proxy::MethodFlags;
use zbus::{Connection, Message, Variant};

use super::owner::{self, Guarded};
use crate::about;
use crate::daemon::call_on;

const NOTIFICATIONS: &str = "org.freedesktop.Notifications";
const NOTIFICATIONS_PATH: &str = "/org/freedesktop/Notifications";
const PORTAL: &str = "org.freedesktop.portal.Desktop";
const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";
const PORTAL_NOTIFICATION: &str = "org.freedesktop.portal.Notification";
/// How long the server has to say what it can do.
const CAPABILITIES_WITHIN: std::time::Duration = std::time::Duration::from_secs(2);

/// A button on a notification. `key` comes back in [`super::Event::NotificationAction`].
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct NoteAction {
    pub key: String,
    pub label: String,
}

/// A notification as the QML writes it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Note {
    pub title: String,
    #[serde(default)]
    pub body: String,
    /// A themed icon name.
    #[serde(default)]
    pub icon: String,
    #[serde(default)]
    pub actions: Vec<NoteAction>,
    /// Shown with high urgency: it stays until dismissed.
    #[serde(default)]
    pub urgent: bool,
}

/// A notification signal, as read off the bus.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Signal {
    /// `org.freedesktop.Notifications.ActionInvoked`: the server's id and the action key.
    Invoked { id: u32, action: String },
    /// `NotificationClosed`: the server's id is free again.
    Closed(u32),
    /// The portal's `ActionInvoked`: the app's own key and the action.
    PortalInvoked { key: String, action: String },
    /// `org.freedesktop.Notifications` changed hands, and whether it has an owner now: the ids
    /// the server before gave mean nothing to the next one.
    ServerChanged(bool),
}

/// Escapes the characters the notification markup reads (`&`, `<`, `>`), so a device name is
/// shown as it is and never formats or links anything.
#[must_use]
pub fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// The `actions` argument of `Notify`: key, label, key, label.
#[must_use]
pub fn actions(note: &Note) -> Vec<String> {
    note.actions
        .iter()
        .flat_map(|a| [a.key.clone(), a.label.clone()])
        .collect()
}

/// The portal's notification dictionary.
#[must_use]
pub fn portal_payload(note: &Note) -> HashMap<&'static str, Variant<'static>> {
    let mut map = HashMap::new();
    map.insert("title", Variant::from(note.title.clone()));
    map.insert("body", Variant::from(note.body.clone()));
    map.insert(
        "priority",
        Variant::from(if note.urgent { "high" } else { "normal" }.to_owned()),
    );
    if !note.icon.is_empty() {
        let icon = ("themed".to_owned(), Variant::from(vec![note.icon.clone()]));
        map.insert("icon", Variant::from(icon));
    }
    let buttons: Vec<HashMap<String, Variant<'static>>> = note
        .actions
        .iter()
        .map(|a| {
            HashMap::from([
                ("label".to_owned(), Variant::from(a.label.clone())),
                ("action".to_owned(), Variant::from(a.key.clone())),
            ])
        })
        .collect();
    if !buttons.is_empty() {
        map.insert("buttons", Variant::from(buttons));
    }
    map
}

/// Notifications through the server or the portal.
pub struct Notifier {
    conn: Connection,
    portal: bool,
    /// The app id, as the desktop entry the notifications come from.
    app_id: String,
    /// Whether the server reads markup in the body (its `body-markup` capability).
    markup: bool,
    /// The server's id for each key shown.
    ids: HashMap<String, u32>,
}

impl Notifier {
    pub async fn new(conn: Connection, portal: bool, app_id: &str) -> Self {
        let mut notifier = Self {
            conn,
            portal,
            app_id: app_id.to_owned(),
            markup: false,
            ids: HashMap::new(),
        };
        notifier.markup = notifier.reads_markup().await;
        notifier
    }

    /// Whether the server running now reads markup in the body. It is not started to be asked
    /// and has [`CAPABILITIES_WITHIN`] to answer, so a server that hangs cannot hold up the rest.
    async fn reads_markup(&self) -> bool {
        if self.portal {
            return false;
        }
        let asked = call_on::<_, Vec<String>>(
            &self.conn,
            NOTIFICATIONS,
            NOTIFICATIONS_PATH,
            NOTIFICATIONS,
            "GetCapabilities",
            MethodFlags::NO_AUTO_START,
            &(),
        );
        let capabilities = super::within(CAPABILITIES_WITHIN, asked).await;
        // a server that cannot say is taken to read markup: escaping is then the safe side
        capabilities
            .and_then(Result::ok)
            .is_none_or(|c| c.iter().any(|c| c == "body-markup"))
    }

    /// The signals that say a button was chosen or a notification closed, only those the server
    /// (or the portal) itself sent, and each change of the server.
    pub async fn signals(&self) -> BoxStream<'static, Signal> {
        let (name, interface) = if self.portal {
            (PORTAL, PORTAL_NOTIFICATION)
        } else {
            (NOTIFICATIONS, NOTIFICATIONS)
        };
        let followed = match owner::rule(name, interface, None) {
            Ok(rule) => owner::follow(&self.conn, name, rule).await,
            Err(error) => Err(error),
        };
        match followed {
            Ok(guarded) => {
                let portal = self.portal;
                guarded
                    .filter_map(move |guarded| future::ready(heard(guarded, portal)))
                    .boxed()
            }
            Err(error) => {
                log::warn!("cannot follow notifications: {error}");
                stream::pending().boxed()
            }
        }
    }

    pub async fn notify(&mut self, key: &str, note: &Note) {
        if self.portal {
            let sent: crate::daemon::Result<()> = call_on(
                &self.conn,
                PORTAL,
                PORTAL_PATH,
                PORTAL_NOTIFICATION,
                "AddNotification",
                MethodFlags::empty(),
                &(key, portal_payload(note)),
            )
            .await;
            if let Err(error) = sent {
                log::warn!("cannot show a notification: {error}");
            }
            return;
        }
        let body = if self.markup {
            escape(&note.body)
        } else {
            note.body.clone()
        };
        let mut hints: HashMap<&str, Variant<'_>> = HashMap::new();
        hints.insert("desktop-entry", Variant::from(self.app_id.as_str()));
        hints.insert(
            "urgency",
            Variant::from(if note.urgent { 2_u8 } else { 1_u8 }),
        );
        let replaces = self.ids.get(key).copied().unwrap_or(0);
        let sent: crate::daemon::Result<u32> = call_on(
            &self.conn,
            NOTIFICATIONS,
            NOTIFICATIONS_PATH,
            NOTIFICATIONS,
            "Notify",
            MethodFlags::empty(),
            &(
                about::TITLE,
                replaces,
                note.icon.as_str(),
                note.title.as_str(),
                body.as_str(),
                actions(note),
                hints,
                -1_i32,
            ),
        )
        .await;
        match sent {
            Ok(id) => {
                self.ids.insert(key.to_owned(), id);
            }
            Err(error) => log::warn!("cannot show a notification: {error}"),
        }
    }

    pub async fn close(&mut self, key: &str) {
        let closed: crate::daemon::Result<()> = if self.portal {
            call_on(
                &self.conn,
                PORTAL,
                PORTAL_PATH,
                PORTAL_NOTIFICATION,
                "RemoveNotification",
                MethodFlags::empty(),
                &(key,),
            )
            .await
        } else if let Some(id) = self.ids.remove(key) {
            call_on(
                &self.conn,
                NOTIFICATIONS,
                NOTIFICATIONS_PATH,
                NOTIFICATIONS,
                "CloseNotification",
                MethodFlags::empty(),
                &(id,),
            )
            .await
        } else {
            Ok(())
        };
        // why: a notification that is already gone is what closing wants
        closed.ok();
    }

    /// Takes a signal in: the key and action it is about, when it is a button on one of this
    /// app's notifications. After a change of server, what the new one reads in a body is asked
    /// again.
    pub async fn heard(&mut self, signal: Signal) -> Option<(String, String)> {
        let changed = matches!(signal, Signal::ServerChanged(_));
        let invoked = self.invoked(signal);
        if changed {
            self.markup = self.reads_markup().await;
        }
        invoked
    }

    /// The key and action a signal is about, when it is a button on one of this app's notifications.
    pub fn invoked(&mut self, signal: Signal) -> Option<(String, String)> {
        match signal {
            Signal::ServerChanged(_) => {
                // the next server numbers from the start: an id kept would replace, and be taken
                // for, a notification that is not this app's
                self.ids.clear();
                None
            }
            Signal::PortalInvoked { key, action } => Some((key, action)),
            Signal::Invoked { id, action } => self
                .ids
                .iter()
                .find(|(_, shown)| **shown == id)
                .map(|(key, _)| (key.clone(), action)),
            Signal::Closed(id) => {
                self.ids.retain(|_, shown| *shown != id);
                None
            }
        }
    }
}

/// What a guarded message says. The portal names a notification by the app's own key, so its
/// owner changing leaves nothing stale.
pub fn heard(guarded: Guarded, portal: bool) -> Option<Signal> {
    match guarded {
        Guarded::Signal(message) => read_signal(&message),
        Guarded::Owner(owned) => (!portal).then_some(Signal::ServerChanged(owned)),
    }
}

fn read_signal(message: &Message) -> Option<Signal> {
    let header = message.header();
    let member = header.member()?.as_str().to_owned();
    let interface = header.interface()?.as_str().to_owned();
    let body = message.body();
    match (interface.as_str(), member.as_str()) {
        (NOTIFICATIONS, "ActionInvoked") => body
            .deserialize::<(u32, String)>()
            .ok()
            .map(|(id, action)| Signal::Invoked { id, action }),
        (NOTIFICATIONS, "NotificationClosed") => body
            .deserialize::<(u32, u32)>()
            .ok()
            .map(|(id, _reason)| Signal::Closed(id)),
        (PORTAL_NOTIFICATION, "ActionInvoked") => body
            .deserialize::<(String, String, Vec<Variant<'_>>)>()
            .ok()
            .map(|(key, action, _)| Signal::PortalInvoked { key, action }),
        _ => None,
    }
}
