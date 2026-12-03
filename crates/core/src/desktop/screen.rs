//! Whether the screen is locked, and whether anything tells (ADR 0029). Natively the app listens
//! to every source the desktop serves: logind's `LockedHint`, `org.freedesktop.ScreenSaver` and
//! `org.gnome.ScreenSaver`. In the Flatpak it uses the Inhibit portal's monitor (ADR 0005), on the
//! desktops whose portal backend reports the lock.

use std::collections::HashMap;

use futures_util::StreamExt;
use futures_util::future;
use futures_util::stream::{self, BoxStream};
use zbus::message::Type as MessageType;
use zbus::{Connection, MatchRule, Message, OwnedObjectPath, OwnedVariant, Variant};

use super::owner::{self, Guarded};
use super::proxy::{
    GnomeScreenSaverProxy, InhibitProxy, LoginPropertiesProxy, LoginProxy, ScreenSaverProxy,
};
use crate::daemon::wire;

const SCREENSAVER: &str = "org.freedesktop.ScreenSaver";
const GNOME_SCREENSAVER: &str = "org.gnome.ScreenSaver";
const LOGIND: &str = "org.freedesktop.login1";
const LOGIND_SESSION: &str = "org.freedesktop.login1.Session";
const PORTAL: &str = "org.freedesktop.portal.Desktop";
const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";
const INHIBIT: &str = "org.freedesktop.portal.Inhibit";

/// The `session-state` of a session that is asked whether it may end.
const QUERY_END: u32 = 2;

/// What the screen lock tells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    /// Whether the screen is locked now.
    Locked(bool),
    /// Whether the desktop tells of the lock at all (ADR 0029). Said at the start and at each
    /// change.
    Available(bool),
}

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

/// Whether the Inhibit portal's monitor tells of the lock on the desktop `current` (the value of
/// `XDG_CURRENT_DESKTOP`, a list split at colons): Plasma's and GNOME's backends do, any other
/// reports false for ever (ADR 0029).
#[must_use]
pub fn portal_offered(current: Option<&str>) -> bool {
    current.is_some_and(|current| {
        current
            .split(':')
            .any(|name| name.eq_ignore_ascii_case("KDE") || name.eq_ignore_ascii_case("GNOME"))
    })
}

/// Whether the screen is locked and whether anything tells, now and at each change. `system` is the
/// system bus, for logind, and `current` the value of `XDG_CURRENT_DESKTOP`.
pub async fn follow(
    session: &Connection,
    system: Option<&Connection>,
    sandboxed: bool,
    current: Option<&str>,
) -> BoxStream<'static, Screen> {
    if sandboxed {
        let unique = session.unique_name().map(ToString::to_string);
        portal_screen(session, unique.as_deref(), portal_offered(current)).await
    } else {
        native(session, system).await
    }
}

/// The two screen savers: the name, interface and path they are served at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Saver {
    Freedesktop,
    Gnome,
}

impl Saver {
    const fn name(self) -> &'static str {
        match self {
            Self::Freedesktop => SCREENSAVER,
            Self::Gnome => GNOME_SCREENSAVER,
        }
    }

    /// The rule for the saver's lock changes.
    pub(super) fn rule(self) -> zbus::Result<MatchRule<'static>> {
        owner::rule(self.name(), self.name(), Some("ActiveChanged"))
    }

    /// Whether the saver running now says the screen is locked.
    async fn active(self, conn: &Connection) -> Option<bool> {
        match self {
            Self::Freedesktop => ScreenSaverProxy::new(conn).await.ok()?.get_active().await,
            Self::Gnome => {
                GnomeScreenSaverProxy::new(conn)
                    .await
                    .ok()?
                    .get_active()
                    .await
            }
        }
        .ok()
    }

    /// What the saver says when asked afresh. `owned`: its name has an owner. A locker is
    /// evidenced by an answer to `GetActive` for `org.freedesktop.ScreenSaver`, whose
    /// inhibit-only servers answer an error, and by an owner for `org.gnome.ScreenSaver`.
    async fn asked(self, conn: &Connection, owned: bool) -> Source {
        let active = self.active(conn).await;
        match self {
            Self::Freedesktop => Source {
                evidenced: active.is_some(),
                locked: active.unwrap_or(false),
            },
            Self::Gnome => Source {
                evidenced: owned,
                locked: owned && active.unwrap_or(false),
            },
        }
    }
}

/// What one source says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Source {
    /// A locker is behind the source.
    evidenced: bool,
    locked: bool,
}

/// The sources together (ADR 0029).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Sources {
    saver: Source,
    gnome: Source,
    /// logind's `LockedHint`.
    hint: bool,
}

impl Sources {
    /// Whether a locker is evidenced, and whether the screen is locked: as soon as any source says
    /// so, the hint only while a locker is evidenced, which bounds a hint left true by a locker
    /// that crashed.
    const fn now(self) -> (bool, bool) {
        let available = self.saver.evidenced || self.gnome.evidenced;
        let locked = self.saver.locked || self.gnome.locked || (self.hint && available);
        (available, locked)
    }
}

/// One saver: what it says now, and what it says after each change. A saver that loses its owner
/// keeps its last state until its name has an owner again, and is then asked afresh: the signal is
/// listened to before it is asked.
async fn saver(conn: &Connection, which: Saver) -> (Source, BoxStream<'static, Source>) {
    let followed = match which.rule() {
        Ok(rule) => owner::follow(conn, which.name(), rule).await,
        Err(error) => Err(error),
    };
    let changes = match followed {
        Ok(changes) => changes,
        Err(error) => {
            log::info!("{} cannot be followed: {error}", which.name());
            return (Source::default(), stream::pending().boxed());
        }
    };
    let owned = owner::owner_of(conn, which.name()).await.is_some();
    let first = which.asked(conn, owned).await;
    let later = stream::unfold(
        (changes, first, conn.clone()),
        move |(mut changes, kept, conn)| async move {
            let next = match changes.next().await? {
                Guarded::Signal(message) => {
                    message
                        .body()
                        .deserialize::<bool>()
                        .map_or(kept, |locked| Source {
                            evidenced: true,
                            locked,
                        })
                }
                Guarded::Owner(true) => which.asked(&conn, true).await,
                Guarded::Owner(false) => Source {
                    evidenced: false,
                    ..kept
                },
            };
            Some((next, (changes, next, conn)))
        },
    );
    (first, later.boxed())
}

/// The path of logind's session of this process: asked for by the process id, else found through
/// the `auto` session's id.
async fn session_path(system: &Connection) -> Option<OwnedObjectPath> {
    let login = LoginProxy::new(system).await.ok()?;
    if let Ok(path) = login.get_session_by_pid(std::process::id()).await {
        return Some(path);
    }
    let auto = LoginPropertiesProxy::builder(system)
        .path("/org/freedesktop/login1/session/auto")
        .build()
        .await
        .ok()?;
    let id: String = auto.get(LOGIND_SESSION, "Id").await.ok()?.try_into().ok()?;
    login.get_session(&id).await.ok()
}

/// logind's `LockedHint` of the session at `path`; `None` when it cannot be read.
async fn locked_hint(system: &Connection, path: &OwnedObjectPath) -> Option<bool> {
    let properties = LoginPropertiesProxy::builder(system)
        .path(path.as_str())
        .build()
        .await
        .ok()?;
    let value = properties.get(LOGIND_SESSION, "LockedHint").await.ok()?;
    bool::try_from(value).ok()
}

/// What a `PropertiesChanged` of the session says of the hint: its new value, or `Err` when the
/// hint is only said to have changed.
fn hint_changed(message: &Message) -> Option<Result<bool, ()>> {
    let body = message.body();
    let (interface, changed, invalidated) = body
        .deserialize::<(String, HashMap<String, OwnedVariant>, Vec<String>)>()
        .ok()?;
    if interface != LOGIND_SESSION {
        return None;
    }
    if let Some(value) = changed.get("LockedHint") {
        return bool::try_from(value).ok().map(Ok);
    }
    invalidated
        .iter()
        .any(|name| name == "LockedHint")
        .then_some(Err(()))
}

/// logind's hint: what it says now, and after each change, on the system bus at the session's real
/// path, from logind's owner alone. Absent (no system bus, no logind, a refused call) it is false
/// and silent. It keeps its last state while logind has no owner, and is read again when one comes.
async fn hint(system: Option<&Connection>) -> (bool, BoxStream<'static, bool>) {
    let absent = || (false, stream::pending().boxed());
    let Some(system) = system else {
        return absent();
    };
    let Some(path) = session_path(system).await else {
        log::info!("logind does not know this session: its lock hint is not followed");
        return absent();
    };
    let rule = MatchRule::builder()
        .msg_type(MessageType::Signal)
        .sender(LOGIND)
        .interface("org.freedesktop.DBus.Properties")
        .member("PropertiesChanged")
        .path(path.clone().into_inner())
        .arg(0, LOGIND_SESSION)
        .build();
    let followed = match rule {
        Ok(rule) => owner::follow(system, LOGIND, rule).await,
        Err(error) => Err(error),
    };
    let changes = match followed {
        Ok(changes) => changes,
        Err(error) => {
            log::info!("logind cannot be followed: {error}");
            return absent();
        }
    };
    let Some(first) = locked_hint(system, &path).await else {
        log::info!("logind has no lock hint: it is not followed");
        return absent();
    };
    let later = stream::unfold(
        (changes, first, system.clone(), path),
        move |(mut changes, kept, system, path)| async move {
            let next = match changes.next().await? {
                Guarded::Signal(message) => match hint_changed(&message) {
                    Some(Ok(hint)) => hint,
                    Some(Err(())) => locked_hint(&system, &path).await.unwrap_or(kept),
                    None => kept,
                },
                Guarded::Owner(true) => locked_hint(&system, &path).await.unwrap_or(kept),
                Guarded::Owner(false) => kept,
            };
            Some((next, (changes, next, system, path)))
        },
    );
    (first, later.boxed())
}

/// What a source said.
enum Update {
    Saver(Source),
    Gnome(Source),
    Hint(bool),
}

/// The three sources together: the state now, then the parts of it that change.
async fn native(session: &Connection, system: Option<&Connection>) -> BoxStream<'static, Screen> {
    let (saver, gnome, hint) = futures_util::join!(
        saver(session, Saver::Freedesktop),
        saver(session, Saver::Gnome),
        hint(system)
    );
    let now = Sources {
        saver: saver.0,
        gnome: gnome.0,
        hint: hint.0,
    };
    let shown = now.now();
    log::info!(
        "screen lock sources: a locker is evidenced: {}, the screen is locked: {}",
        shown.0,
        shown.1
    );
    let updates = stream::select_all([
        saver.1.map(Update::Saver).boxed(),
        gnome.1.map(Update::Gnome).boxed(),
        hint.1.map(Update::Hint).boxed(),
    ]);
    let later = updates
        .scan((now, shown), |(sources, shown), update| {
            match update {
                Update::Saver(source) => sources.saver = source,
                Update::Gnome(source) => sources.gnome = source,
                Update::Hint(hint) => sources.hint = hint,
            }
            let next = sources.now();
            let mut said = Vec::new();
            if next.0 != shown.0 {
                said.push(Screen::Available(next.0));
            }
            if next.1 != shown.1 {
                said.push(Screen::Locked(next.1));
            }
            *shown = next;
            future::ready(Some(said))
        })
        .flat_map(stream::iter);
    stream::iter([Screen::Available(shown.0), Screen::Locked(shown.1)])
        .chain(later)
        .boxed()
}

/// The Inhibit portal's monitor, offered or not: the lock it tells, after whether it is offered.
pub(super) async fn portal_screen(
    conn: &Connection,
    unique: Option<&str>,
    offered: bool,
) -> BoxStream<'static, Screen> {
    let followed = if let (true, Some(unique)) = (offered, unique) {
        portal_as(conn, unique).await
    } else if offered {
        Err(zbus::Error::Failure(
            "the connection has no name".to_owned(),
        ))
    } else {
        log::info!("the portal's monitor tells nothing on this desktop: no screen lock");
        Err(zbus::Error::Unsupported)
    };
    match followed {
        Ok(locks) => stream::once(future::ready(Screen::Available(true)))
            .chain(locks.map(Screen::Locked))
            .boxed(),
        Err(error) => {
            log::info!("the screen lock cannot be followed: {error}");
            stream::once(future::ready(Screen::Available(false)))
                .chain(stream::pending())
                .boxed()
        }
    }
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
    let created = async {
        let portal = wire(InhibitProxy::new(conn).await)?;
        wire(portal.create_monitor("", &options).await)
    };
    created
        .await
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
    InhibitProxy::new(conn)
        .await?
        .query_end_response(session)
        .await
}
