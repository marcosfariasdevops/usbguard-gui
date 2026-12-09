use std::collections::HashMap;
use std::os::unix::net::UnixStream;
use std::sync::{Arc, Mutex};

use futures_executor::block_on;
use futures_util::StreamExt;
use futures_util::stream::BoxStream;
use zbus::message::Flags;
use zbus::proxy::MethodFlags;
use zbus::{Connection, Message, OwnedVariant, connection};

use self::fake::{Desk, OWNER, STRANGER, State, within};
use super::notify::{Signal, actions, escape, portal_payload};
use super::owner::{Guarded, from_owner, guard};
use super::proxy::{
    ApplicationProxy, BackgroundProxy, GnomeScreenSaverProxy, InhibitProxy, LoginPropertiesProxy,
    LoginProxy, NotificationsProxy, PortalNotificationProxy, ScreenSaverProxy,
    WatcherPropertiesProxy, WatcherProxy,
};
use super::screen::{Saver, Screen, portal_state, session_handle};
use super::tray::{ITEM_PATH, MENU_PATH, Tray};
use super::*;
use crate::daemon::call_on;
use crate::recorder::{named, peer, record};

mod fake;
mod screen_sources;

/// The app id the tests serve under.
const APP_ID: &str = "dev.marcosfarias.UsbguardGui.Kde";
const NOTIFICATIONS: &str = "org.freedesktop.Notifications";
const NOTIFICATIONS_PATH: &str = "/org/freedesktop/Notifications";
const SCREENSAVER: &str = "org.freedesktop.ScreenSaver";
const PORTAL: &str = "org.freedesktop.portal.Desktop";
const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";

/// A menu item that does something.
fn item(key: &str, label: &str) -> MenuItem {
    MenuItem {
        key: key.to_owned(),
        label: label.to_owned(),
        enabled: true,
        ..MenuItem::default()
    }
}

fn menu() -> Vec<MenuItem> {
    vec![
        MenuItem {
            icon: "window".to_owned(),
            ..item("open", "Open USBGuard")
        },
        MenuItem {
            separator: true,
            enabled: true,
            ..MenuItem::default()
        },
        MenuItem {
            children: vec![
                MenuItem {
                    checked: Some(true),
                    ..item("protected", "Protected")
                },
                MenuItem {
                    checked: Some(false),
                    enabled: false,
                    ..item("locked", "Locked")
                },
            ],
            ..item("", "Protection")
        },
        item("quit", "Quit"),
    ]
}

/// Serves a tray on a socket pair; returns it, the client end, and what it reported.
///
/// The tray is served as the server end is built: served on it afterwards, a call the client
/// makes at once may reach the server before its object server listens, and is never answered
/// (#76).
fn serve() -> (Tray, Connection, Arc<Mutex<Vec<Event>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let (server_end, client_end) = UnixStream::pair().unwrap();
    let server = connection::Builder::unix_stream(server_end)
        .server(zbus::Guid::generate())
        .p2p();
    let client = connection::Builder::unix_stream(client_end).p2p();
    let heard = Arc::clone(&seen);
    let tray = Tray::build(server, APP_ID, move |e| heard.lock().unwrap().push(e));
    let (tray, client) = block_on(async { futures_util::try_join!(tray, client.build()) }).unwrap();
    (tray, client, seen)
}

fn call<B, R>(conn: &Connection, path: &str, interface: &str, method: &str, body: &B) -> R
where
    B: serde::Serialize + zbus::DynamicType,
    R: for<'d> zbus::wire::DynamicDeserialize<'d>,
{
    block_on(call_on(
        conn,
        "x.peer",
        path,
        interface,
        method,
        MethodFlags::empty(),
        body,
    ))
    .unwrap()
}

fn property(conn: &Connection, path: &str, interface: &str, name: &str) -> OwnedVariant {
    call(
        conn,
        path,
        "org.freedesktop.DBus.Properties",
        "Get",
        &(interface, name),
    )
}

type Layout = (i32, HashMap<String, OwnedVariant>, Vec<OwnedVariant>);
type ToolTip = (String, Vec<(i32, i32, Vec<u8>)>, String, String);

fn layout(conn: &Connection, parent: i32, depth: i32) -> (u32, Layout) {
    call(
        conn,
        MENU_PATH,
        "com.canonical.dbusmenu",
        "GetLayout",
        &(parent, depth, Vec::<String>::new()),
    )
}

fn label(props: &HashMap<String, OwnedVariant>) -> String {
    props
        .get("label")
        .and_then(|v| String::try_from(v.clone()).ok())
        .unwrap_or_default()
}

fn child(value: &OwnedVariant) -> Layout {
    Layout::try_from(value.clone()).unwrap()
}

#[test]
fn the_item_shows_the_look_it_is_given() {
    let (tray, conn, _) = serve();
    let look = Look {
        icon: "security-high".to_owned(),
        title: "USBGuard".to_owned(),
        tooltip: "Protected".to_owned(),
        attention: false,
    };
    block_on(tray.update(look, menu()));
    let item = "org.kde.StatusNotifierItem";
    let icon = String::try_from(property(&conn, ITEM_PATH, item, "IconName")).unwrap();
    assert_eq!(icon, "security-high");
    let status = String::try_from(property(&conn, ITEM_PATH, item, "Status")).unwrap();
    assert_eq!(status, "Active");
    let tip: ToolTip = property(&conn, ITEM_PATH, item, "ToolTip")
        .try_into()
        .unwrap();
    assert_eq!((tip.2.as_str(), tip.3.as_str()), ("USBGuard", "Protected"));
    let menu_path =
        zbus::OwnedObjectPath::try_from(property(&conn, ITEM_PATH, item, "Menu")).unwrap();
    assert_eq!(menu_path.as_str(), MENU_PATH);
}

#[test]
fn the_menu_lays_out_items_submenus_and_radio_marks() {
    let (tray, conn, _) = serve();
    block_on(tray.update(Look::default(), menu()));
    let (revision, (root, _, items)) = layout(&conn, 0, -1);
    assert_eq!((revision, root), (1, 0));
    let items: Vec<Layout> = items.iter().map(child).collect();
    assert_eq!(items.len(), 4);
    assert_eq!(label(&items[0].1), "Open USBGuard");
    let separator = String::try_from(items[1].1["type"].clone()).unwrap();
    assert_eq!(separator, "separator");
    let submenu: Vec<Layout> = items[2].2.iter().map(child).collect();
    assert_eq!(label(&submenu[0].1), "Protected");
    assert_eq!(
        i32::try_from(submenu[0].1["toggle-state"].clone()).unwrap(),
        1
    );
    assert_eq!(
        i32::try_from(submenu[1].1["toggle-state"].clone()).unwrap(),
        0
    );
    assert!(!bool::try_from(submenu[1].1["enabled"].clone()).unwrap());
    // depth 0: the item alone
    let (_, (_, _, none)) = layout(&conn, items[2].0, 0);
    assert_eq!(none.len(), 0);
}

#[test]
fn a_label_shows_underscores_as_they_are() {
    let (tray, conn, _) = serve();
    let items = vec![MenuItem {
        key: "d".to_owned(),
        label: "my_stick".to_owned(),
        enabled: true,
        ..MenuItem::default()
    }];
    block_on(tray.update(Look::default(), items));
    let (_, (_, _, items)) = layout(&conn, 0, -1);
    assert_eq!(label(&child(&items[0]).1), "my__stick");
}

#[test]
fn clicks_and_chosen_items_are_reported_by_key() {
    let (tray, conn, seen) = serve();
    block_on(tray.update(Look::default(), menu()));
    let (_, (_, _, items)) = layout(&conn, 0, -1);
    let quit = child(&items[3]).0;
    let nothing = zbus::Variant::from(0_i32);
    let () = call(
        &conn,
        MENU_PATH,
        "com.canonical.dbusmenu",
        "Event",
        &(quit, "clicked", &nothing, 0_u32),
    );
    let () = call(
        &conn,
        MENU_PATH,
        "com.canonical.dbusmenu",
        "Event",
        &(quit, "hovered", &nothing, 0_u32),
    );
    let () = call(
        &conn,
        ITEM_PATH,
        "org.kde.StatusNotifierItem",
        "Activate",
        &(0_i32, 0_i32),
    );
    assert_eq!(
        *seen.lock().unwrap(),
        [Event::Triggered("quit".to_owned()), Event::Activated]
    );
}

fn click(conn: &Connection, id: i32) {
    let nothing = zbus::Variant::from(0_i32);
    let () = call(
        conn,
        MENU_PATH,
        "com.canonical.dbusmenu",
        "Event",
        &(id, "clicked", &nothing, 0_u32),
    );
}

fn device(key: &str) -> MenuItem {
    MenuItem {
        key: key.to_owned(),
        label: key.to_owned(),
        enabled: true,
        ..MenuItem::default()
    }
}

/// Every id of a layout, the root's first.
fn ids((id, _, children): &Layout) -> Vec<i32> {
    let mut all = vec![*id];
    for item in children {
        all.extend(ids(&child(item)));
    }
    all
}

#[test]
fn a_click_on_a_stale_menu_reaches_the_item_that_was_clicked() {
    let (tray, conn, seen) = serve();
    block_on(tray.update(Look::default(), menu()));
    let (_, (_, _, items)) = layout(&conn, 0, -1);
    let quit = child(&items[3]).0;
    // a device is plugged in while the panel shows the menu it fetched
    let mut longer = menu();
    longer.insert(0, device("device-7"));
    block_on(tray.update(Look::default(), longer));
    let (_, (_, _, items)) = layout(&conn, 0, -1);
    assert_eq!(child(&items[4]).0, quit);
    click(&conn, quit);
    assert_eq!(*seen.lock().unwrap(), [Event::Triggered("quit".to_owned())]);
}

#[test]
fn a_click_on_an_item_that_is_gone_does_nothing() {
    let (tray, conn, seen) = serve();
    let mut with_device = menu();
    with_device.insert(0, device("device-7"));
    block_on(tray.update(Look::default(), with_device));
    let (_, (_, _, items)) = layout(&conn, 0, -1);
    let gone = child(&items[0]).0;
    let quit = child(&items[4]).0;
    // the device is unplugged and another one comes: it does not get the id that is free
    let mut other = menu();
    other.insert(0, device("device-8"));
    block_on(tray.update(Look::default(), other));
    click(&conn, gone);
    assert_eq!(*seen.lock().unwrap(), []);
    let nothing = zbus::Variant::from(0_i32);
    let unknown: Vec<i32> = call(
        &conn,
        MENU_PATH,
        "com.canonical.dbusmenu",
        "EventGroup",
        &(vec![
            (gone, "clicked", &nothing, 0_u32),
            (quit, "clicked", &nothing, 0_u32),
        ],),
    );
    assert_eq!(unknown, [gone]);
    assert_eq!(*seen.lock().unwrap(), [Event::Triggered("quit".to_owned())]);
}

#[test]
fn ids_are_unique_in_a_layout_and_the_root_is_zero() {
    let (tray, conn, seen) = serve();
    // two items with one key, and items without a key at both levels
    let mut items = menu();
    items.push(device("quit"));
    items.push(MenuItem {
        separator: true,
        ..MenuItem::default()
    });
    block_on(tray.update(Look::default(), items));
    let (_, root) = layout(&conn, 0, -1);
    let all = ids(&root);
    assert_eq!(all[0], 0);
    assert_eq!(all.len(), 9);
    let unique: std::collections::HashSet<i32> = all.iter().copied().collect();
    assert_eq!(unique.len(), all.len(), "{all:?}");
    // an item without a key triggers nothing, wherever it is
    click(&conn, child(&root.2[1]).0);
    click(&conn, child(&root.2[2]).0);
    assert_eq!(*seen.lock().unwrap(), []);
    // each of the two items with one key is reported by it
    click(&conn, child(&root.2[3]).0);
    click(&conn, child(&root.2[4]).0);
    assert_eq!(
        *seen.lock().unwrap(),
        [
            Event::Triggered("quit".to_owned()),
            Event::Triggered("quit".to_owned())
        ]
    );
}

#[test]
fn a_new_menu_raises_the_revision_and_the_same_one_does_not() {
    let (tray, conn, _) = serve();
    block_on(tray.update(Look::default(), menu()));
    block_on(tray.update(Look::default(), menu()));
    assert_eq!(layout(&conn, 0, -1).0, 1);
    block_on(tray.update(Look::default(), Vec::new()));
    assert_eq!(layout(&conn, 0, -1).0, 2);
}

#[test]
fn device_text_never_becomes_markup() {
    assert_eq!(
        escape("<b>Internal</b> & co"),
        "&lt;b&gt;Internal&lt;/b&gt; &amp; co"
    );
}

#[test]
fn a_note_becomes_actions_and_a_portal_payload() {
    let note = Note {
        title: "Blocked".to_owned(),
        body: "Stick".to_owned(),
        icon: "drive-removable-media-usb".to_owned(),
        actions: vec![action("allow", "Allow"), action("block", "Block")],
        ..Note::default()
    };
    assert_eq!(actions(&note), ["allow", "Allow", "block", "Block"]);
    let payload = portal_payload(&note);
    assert_eq!(
        String::try_from(payload["priority"].clone()).unwrap(),
        "normal"
    );
    assert!(payload.contains_key("buttons"));
    let quiet = Note {
        title: "t".to_owned(),
        ..Note::default()
    };
    assert!(!portal_payload(&quiet).contains_key("buttons"));
}

#[test]
fn a_notification_button_is_mapped_back_to_its_key_until_it_closes() {
    let conn = block_on(async {
        let (a, b) = UnixStream::pair().unwrap();
        let server = connection::Builder::unix_stream(a)
            .server(zbus::Guid::generate())
            .p2p()
            .build();
        let client = connection::Builder::unix_stream(b).p2p().build();
        futures_util::try_join!(server, client)
    })
    .unwrap()
    .1;
    let mut notifier = block_on(notify::Notifier::new(conn, true, APP_ID));
    assert_eq!(
        notifier.invoked(Signal::PortalInvoked {
            key: "device-3".to_owned(),
            action: "allow".to_owned()
        }),
        Some(("device-3".to_owned(), "allow".to_owned()))
    );
    assert_eq!(
        notifier.invoked(Signal::Invoked {
            id: 9,
            action: "x".to_owned()
        }),
        None
    );
}

fn monitor_state(locked: bool, session: u32) -> HashMap<String, zbus::Variant<'static>> {
    HashMap::from([
        ("screensaver-active".to_owned(), zbus::Variant::from(locked)),
        ("session-state".to_owned(), zbus::Variant::from(session)),
    ])
}

#[test]
fn the_portal_monitor_says_when_the_screen_is_locked() {
    let locked = HashMap::from([("screensaver-active".to_owned(), zbus::Variant::from(true))]);
    let state = portal_state(&locked);
    assert_eq!((state.locked, state.query_end), (Some(true), false));
    let state = portal_state(&HashMap::new());
    assert_eq!((state.locked, state.query_end), (None, false));
}

#[test]
fn the_portal_monitor_says_when_the_session_asks_to_end() {
    // 1: running, 2: query end, 3: ending
    let state = portal_state(&monitor_state(false, 2));
    assert_eq!((state.locked, state.query_end), (Some(false), true));
    assert!(!portal_state(&monitor_state(false, 1)).query_end);
    assert!(!portal_state(&monitor_state(true, 3)).query_end);
    assert_eq!(portal_state(&monitor_state(true, 3)).locked, Some(true));
}

#[test]
fn the_monitors_session_is_named_after_the_connection() {
    assert_eq!(
        session_handle(":1.42", "token"),
        "/org/freedesktop/portal/desktop/session/1_42/token"
    );
}

#[test]
fn a_session_that_asks_to_end_is_answered_once() {
    block_on(async {
        let (desk, conn) = Desk::serve(State::default()).await;
        let mut locks = screen::portal_as(&conn, fake::APP).await.unwrap();
        let token = desk.state().monitors[0].clone();
        let mine = session_handle(fake::APP, &token);
        let mine = zbus::ObjectPath::try_from(mine.as_str()).unwrap();
        let other = session_handle(fake::APP, "another");
        let other = zbus::ObjectPath::try_from(other.as_str()).unwrap();
        let inhibit = "org.freedesktop.portal.Inhibit";
        // another monitor's state, another process's word, then the monitor's own
        let asked = monitor_state(true, 2);
        desk.signal(
            OWNER,
            PORTAL_PATH,
            inhibit,
            "StateChanged",
            &(&other, &asked),
        )
        .await;
        desk.signal(
            STRANGER,
            PORTAL_PATH,
            inhibit,
            "StateChanged",
            &(&mine, &asked),
        )
        .await;
        let locked = monitor_state(true, 1);
        desk.signal(
            OWNER,
            PORTAL_PATH,
            inhibit,
            "StateChanged",
            &(&mine, &locked),
        )
        .await;
        assert_eq!(within(locks.next()).await, Some(Screen::Locked(true)));
        desk.round_trip(&conn).await;
        assert_eq!(desk.state().answered, [""; 0]);
        let asked = monitor_state(false, 2);
        desk.signal(
            OWNER,
            PORTAL_PATH,
            inhibit,
            "StateChanged",
            &(&mine, &asked),
        )
        .await;
        let ending = monitor_state(false, 3);
        desk.signal(
            OWNER,
            PORTAL_PATH,
            inhibit,
            "StateChanged",
            &(&mine, &ending),
        )
        .await;
        // the lock state is told as before
        assert_eq!(within(locks.next()).await, Some(Screen::Locked(false)));
        assert_eq!(within(locks.next()).await, Some(Screen::Locked(false)));
        within(async {
            while desk.state().answered.is_empty() {
                desk.round_trip(&conn).await;
            }
        })
        .await;
        desk.round_trip(&conn).await;
        assert_eq!(desk.state().answered, [mine.as_str()]);
    });
}

#[test]
fn only_the_screen_savers_own_signal_says_the_screen_locked() {
    let rule = Saver::Freedesktop.rule().unwrap();
    assert_eq!(
        rule.sender().map(ToString::to_string).as_deref(),
        Some("org.freedesktop.ScreenSaver")
    );
    assert_eq!(
        rule.interface().map(ToString::to_string).as_deref(),
        Some("org.freedesktop.ScreenSaver")
    );
}

/// A signal as the bus hands it to the app, sent by `sender` to `to` (`None`: broadcast).
fn signal<B>(sender: &str, to: Option<&str>, interface: &str, member: &str, body: &B) -> Message
where
    B: serde::Serialize + zbus::DynamicType,
{
    let message = Message::signal("/x", interface, member).sender(sender);
    match to {
        Some(to) => message.destination(to),
        None => message,
    }
    .build(body)
    .unwrap()
}

fn owner_changed(sender: &str, name: &str, new: &str) -> Message {
    let bus = "org.freedesktop.DBus";
    signal(sender, None, bus, "NameOwnerChanged", &(name, OWNER, new))
}

/// The lock changes among what a guarded stream gave, and the changes of owner as they are.
fn lock_changes(guarded: Vec<Guarded>) -> Vec<Result<bool, bool>> {
    guarded
        .into_iter()
        .map(|guarded| match guarded {
            Guarded::Signal(message) => Ok(message.body().deserialize::<bool>().unwrap()),
            Guarded::Owner(owned) => Err(owned),
        })
        .collect()
}

#[test]
fn a_signal_counts_only_when_the_services_owner_sent_it() {
    let active = |sender, to| signal(sender, to, SCREENSAVER, "ActiveChanged", &(false,));
    assert!(from_owner(&active(OWNER, None), Some(OWNER)));
    assert!(from_owner(&active(OWNER, Some(fake::APP)), Some(OWNER)));
    // another process of the session, broadcasting or writing to the app directly
    assert!(!from_owner(&active(STRANGER, None), Some(OWNER)));
    assert!(!from_owner(&active(STRANGER, Some(fake::APP)), Some(OWNER)));
    // a service nobody owns sends nothing
    assert!(!from_owner(&active(STRANGER, None), None));
    // a message that names no sender is nobody's
    let unsigned = Message::signal("/x", SCREENSAVER, "ActiveChanged")
        .build(&(false,))
        .unwrap();
    assert!(!from_owner(&unsigned, Some(OWNER)));
}

#[test]
fn signals_follow_the_owner_as_the_bus_tells_of_it() {
    let active = |sender, locked: bool| {
        signal(
            sender,
            Some(fake::APP),
            SCREENSAVER,
            "ActiveChanged",
            &(locked,),
        )
    };
    let next = ":1.50";
    let changes = vec![
        // a change of another name, and one that is not the bus's own word
        owner_changed("org.freedesktop.DBus", NOTIFICATIONS, STRANGER),
        owner_changed(STRANGER, SCREENSAVER, STRANGER),
        owner_changed("org.freedesktop.DBus", SCREENSAVER, next),
    ];
    // the three changes are taken first, so every signal is held against the last owner
    let signals = vec![
        active(OWNER, true),
        active(STRANGER, true),
        active(next, false),
    ];
    let guarded = block_on(
        guard(
            SCREENSAVER,
            Some(OWNER.to_owned()),
            futures_util::stream::iter(changes),
            futures_util::stream::iter(signals),
        )
        .collect::<Vec<_>>(),
    );
    assert_eq!(lock_changes(guarded), [Err(true), Ok(false)]);
    // before any change, the owner found at the start is the one believed
    let guarded = block_on(
        guard(
            SCREENSAVER,
            Some(OWNER.to_owned()),
            futures_util::stream::iter(Vec::new()),
            futures_util::stream::iter(vec![active(STRANGER, false), active(OWNER, true)]),
        )
        .collect::<Vec<_>>(),
    );
    assert_eq!(lock_changes(guarded), [Ok(true)]);
    // a name left without an owner: nobody is believed until it has one again
    let gone = vec![owner_changed("org.freedesktop.DBus", SCREENSAVER, "")];
    let guarded = block_on(
        guard(
            SCREENSAVER,
            Some(OWNER.to_owned()),
            futures_util::stream::iter(gone),
            futures_util::stream::iter(vec![active(OWNER, false)]),
        )
        .collect::<Vec<_>>(),
    );
    assert_eq!(lock_changes(guarded), [Err(false)]);
}

fn action(key: &str, label: &str) -> NoteAction {
    NoteAction {
        key: key.to_owned(),
        label: label.to_owned(),
    }
}

fn blocked() -> Note {
    Note {
        title: "Blocked".to_owned(),
        actions: vec![action("allow", "Allow")],
        ..Note::default()
    }
}

#[test]
fn a_notification_button_counts_only_from_the_server() {
    block_on(async {
        let (desk, conn) = Desk::serve(State::default()).await;
        let mut notifier = notify::Notifier::new(conn, false, APP_ID).await;
        let mut signals = notifier.signals().await;
        notifier.notify("device-3", &blocked()).await;
        let id = desk.state().last_id;
        // another process presses Allow for the user, and frees the id
        let invoked = (id, "allow");
        desk.signal(
            STRANGER,
            NOTIFICATIONS_PATH,
            NOTIFICATIONS,
            "ActionInvoked",
            &invoked,
        )
        .await;
        let closed = (id, 2_u32);
        desk.signal(
            STRANGER,
            NOTIFICATIONS_PATH,
            NOTIFICATIONS,
            "NotificationClosed",
            &closed,
        )
        .await;
        let invoked = (id, "default");
        desk.signal(
            OWNER,
            NOTIFICATIONS_PATH,
            NOTIFICATIONS,
            "ActionInvoked",
            &invoked,
        )
        .await;
        let heard = within(signals.next()).await.unwrap();
        assert_eq!(
            notifier.heard(heard).await,
            Some(("device-3".to_owned(), "default".to_owned()))
        );
        desk.signal(
            OWNER,
            NOTIFICATIONS_PATH,
            NOTIFICATIONS,
            "NotificationClosed",
            &closed,
        )
        .await;
        let heard = within(signals.next()).await.unwrap();
        assert_eq!(heard, Signal::Closed(id));
    });
}

#[test]
fn a_new_notification_server_starts_with_no_ids() {
    block_on(async {
        let (desk, conn) = Desk::serve(State::default()).await;
        let mut notifier = notify::Notifier::new(conn, false, APP_ID).await;
        let mut signals = notifier.signals().await;
        notifier.notify("device-3", &blocked()).await;
        let id = desk.state().last_id;
        // the server restarts: its ids start again, and may be another app's
        let next = ":1.50";
        desk.owner_changed(NOTIFICATIONS, next).await;
        let heard = within(signals.next()).await.unwrap();
        assert_eq!(heard, Signal::ServerChanged(true));
        assert_eq!(notifier.heard(heard).await, None);
        let invoked = (id, "allow");
        desk.signal(
            next,
            NOTIFICATIONS_PATH,
            NOTIFICATIONS,
            "ActionInvoked",
            &invoked,
        )
        .await;
        let heard = within(signals.next()).await.unwrap();
        assert_eq!(
            heard,
            Signal::Invoked {
                id,
                action: "allow".to_owned()
            }
        );
        assert_eq!(notifier.heard(heard).await, None);
        notifier.notify("device-3", &blocked()).await;
        assert_eq!(desk.state().replaced, [0, 0]);
    });
}

#[test]
fn a_portal_notification_button_counts_only_from_the_portal() {
    block_on(async {
        let (desk, conn) = Desk::serve(State::default()).await;
        let notifier = notify::Notifier::new(conn, true, APP_ID).await;
        let mut signals = notifier.signals().await;
        let interface = "org.freedesktop.portal.Notification";
        let nothing: Vec<zbus::Variant<'_>> = Vec::new();
        let forged = ("device-3", "allow", &nothing);
        desk.signal(STRANGER, PORTAL_PATH, interface, "ActionInvoked", &forged)
            .await;
        // the portal names a notification by the app's key, so its restart leaves nothing stale
        desk.owner_changed(PORTAL, OWNER).await;
        let real = ("device-3", "block", &nothing);
        desk.signal(OWNER, PORTAL_PATH, interface, "ActionInvoked", &real)
            .await;
        assert_eq!(
            within(signals.next()).await,
            Some(Signal::PortalInvoked {
                key: "device-3".to_owned(),
                action: "block".to_owned()
            })
        );
    });
}

#[test]
fn a_lock_change_counts_only_from_the_screen_saver() {
    block_on(async {
        let state = State {
            locked: true,
            ..State::default()
        };
        let (desk, conn) = Desk::serve(state).await;
        let mut locks = screen::follow(&conn, None, false, None).await;
        assert_eq!(within(locks.next()).await, Some(Screen::Available(true)));
        assert_eq!(within(locks.next()).await, Some(Screen::Locked(true)));
        // another process says the screen was unlocked, to the app alone
        let path = "/org/freedesktop/ScreenSaver";
        desk.signal(STRANGER, path, SCREENSAVER, "ActiveChanged", &(false,))
            .await;
        desk.signal(OWNER, path, SCREENSAVER, "ActiveChanged", &(true,))
            .await;
        desk.signal(OWNER, path, SCREENSAVER, "ActiveChanged", &(false,))
            .await;
        // the owner's true changes nothing
        assert_eq!(within(locks.next()).await, Some(Screen::Locked(false)));
    });
}

const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const WATCHER_PATH: &str = "/StatusNotifierWatcher";

/// The app's tray on a fake desktop whose watcher says `host`, put up as the app puts it up;
/// with what the watcher tells and what the tray reported.
async fn tray_on(
    host: Option<bool>,
) -> (
    Desk,
    Tray,
    BoxStream<'static, tray::Watch>,
    Arc<Mutex<Vec<Event>>>,
) {
    let state = State {
        host,
        ..State::default()
    };
    let (desk, conn) = Desk::serve(state).await;
    let seen = Arc::new(Mutex::new(Vec::new()));
    let heard = Arc::clone(&seen);
    let name = Some(fake::APP.to_owned());
    let mut tray = Tray::serve_as(&conn, name, APP_ID, move |e| heard.lock().unwrap().push(e))
        .await
        .unwrap();
    let watcher = tray::watcher(&conn).await.unwrap();
    tray.watched(tray::Watch::Owner(true)).await;
    (desk, tray, watcher, seen)
}

#[test]
fn a_watcher_with_no_host_is_no_tray() {
    block_on(async {
        let (desk, _tray, _watcher, seen) = tray_on(Some(false)).await;
        assert_eq!(desk.state().items, [fake::APP]);
        assert_eq!(*seen.lock().unwrap(), [Event::TrayAvailable(false)]);
    });
}

#[test]
fn a_watcher_that_cannot_say_whether_it_has_a_host_is_no_tray() {
    block_on(async {
        let (desk, _tray, _watcher, seen) = tray_on(None).await;
        assert_eq!(desk.state().items, [fake::APP]);
        assert_eq!(*seen.lock().unwrap(), [Event::TrayAvailable(false)]);
    });
}

#[test]
fn the_tray_comes_and_goes_with_the_host() {
    block_on(async {
        let (desk, mut tray, mut watcher, seen) = tray_on(Some(false)).await;
        // another process says a host came: the watcher's property is what counts, and it is not asked
        desk.state().host = Some(true);
        desk.signal(
            STRANGER,
            WATCHER_PATH,
            WATCHER,
            "StatusNotifierHostRegistered",
            &(),
        )
        .await;
        desk.state().host = Some(false);
        desk.signal(
            OWNER,
            WATCHER_PATH,
            WATCHER,
            "StatusNotifierItemRegistered",
            &("x",),
        )
        .await;
        desk.state().host = Some(true);
        desk.signal(
            OWNER,
            WATCHER_PATH,
            WATCHER,
            "StatusNotifierHostRegistered",
            &(),
        )
        .await;
        let change = within(watcher.next()).await.unwrap();
        assert_eq!(change, tray::Watch::Hosts);
        tray.watched(change).await;
        desk.state().host = Some(false);
        desk.signal(
            OWNER,
            WATCHER_PATH,
            WATCHER,
            "StatusNotifierHostUnregistered",
            &(),
        )
        .await;
        let change = within(watcher.next()).await.unwrap();
        tray.watched(change).await;
        assert_eq!(
            *seen.lock().unwrap(),
            [
                Event::TrayAvailable(false),
                Event::TrayAvailable(true),
                Event::TrayAvailable(false)
            ]
        );
        // the item was registered once: a host that comes later finds it with the watcher
        assert_eq!(desk.state().items.len(), 1);
    });
}

#[test]
fn a_watcher_that_restarts_is_given_the_item_again() {
    block_on(async {
        let (desk, mut tray, mut watcher, seen) = tray_on(Some(true)).await;
        desk.owner_changed(WATCHER, "").await;
        let change = within(watcher.next()).await.unwrap();
        assert_eq!(change, tray::Watch::Owner(false));
        tray.watched(change).await;
        desk.owner_changed(WATCHER, OWNER).await;
        let change = within(watcher.next()).await.unwrap();
        tray.watched(change).await;
        assert_eq!(
            *seen.lock().unwrap(),
            [
                Event::TrayAvailable(true),
                Event::TrayAvailable(false),
                Event::TrayAvailable(true)
            ]
        );
        assert_eq!(desk.state().items.len(), 2);
    });
}

#[test]
fn a_watcher_that_did_not_take_the_item_is_asked_again_when_a_host_comes() {
    block_on(async {
        let state = State {
            host: Some(false),
            refuses_items: true,
            ..State::default()
        };
        let (desk, conn) = Desk::serve(state).await;
        let seen = Arc::new(Mutex::new(Vec::new()));
        let heard = Arc::clone(&seen);
        let name = Some(fake::APP.to_owned());
        let mut tray = Tray::serve_as(&conn, name, APP_ID, move |e| heard.lock().unwrap().push(e))
            .await
            .unwrap();
        let mut watcher = tray::watcher(&conn).await.unwrap();
        tray.watched(tray::Watch::Owner(true)).await;
        assert_eq!(desk.state().items, [""; 0]);
        desk.state().refuses_items = false;
        desk.state().host = Some(true);
        desk.signal(
            OWNER,
            WATCHER_PATH,
            WATCHER,
            "StatusNotifierHostRegistered",
            &(),
        )
        .await;
        let change = within(watcher.next()).await.unwrap();
        tray.watched(change).await;
        assert_eq!(desk.state().items, [fake::APP]);
        assert_eq!(
            *seen.lock().unwrap(),
            [Event::TrayAvailable(false), Event::TrayAvailable(true)]
        );
    });
}

#[test]
fn a_screen_saver_that_restarts_is_asked_for_the_lock_state() {
    block_on(async {
        let state = State {
            absent: vec!["org.gnome.ScreenSaver".to_owned()],
            ..State::default()
        };
        let (desk, conn) = Desk::serve(state).await;
        let mut locks = screen::follow(&conn, None, false, None).await;
        assert_eq!(within(locks.next()).await, Some(Screen::Available(true)));
        assert_eq!(within(locks.next()).await, Some(Screen::Locked(false)));
        desk.state().locked = true;
        let next = ":1.50";
        desk.owner_changed(SCREENSAVER, next).await;
        assert_eq!(within(locks.next()).await, Some(Screen::Locked(true)));
        // and the new one is the one believed
        let path = "/org/freedesktop/ScreenSaver";
        desk.signal(OWNER, path, SCREENSAVER, "ActiveChanged", &(true,))
            .await;
        desk.signal(next, path, SCREENSAVER, "ActiveChanged", &(false,))
            .await;
        assert_eq!(within(locks.next()).await, Some(Screen::Locked(false)));
    });
}

#[test]
fn a_portal_that_restarts_is_asked_for_the_monitor_again() {
    block_on(async {
        let (desk, conn) = Desk::serve(State::default()).await;
        let mut locks = screen::portal_as(&conn, fake::APP).await.unwrap();
        let next = ":1.50";
        desk.owner_changed(PORTAL, next).await;
        let mine = session_handle(fake::APP, &desk.state().monitors[0]);
        let mine = zbus::ObjectPath::try_from(mine.as_str()).unwrap();
        let inhibit = "org.freedesktop.portal.Inhibit";
        let locked = monitor_state(true, 1);
        desk.signal(
            next,
            PORTAL_PATH,
            inhibit,
            "StateChanged",
            &(&mine, &locked),
        )
        .await;
        // the stream makes the monitor again on its way to the new portal's first word
        assert_eq!(within(locks.next()).await, Some(Screen::Available(true)));
        assert_eq!(within(locks.next()).await, Some(Screen::Locked(true)));
        let monitors = desk.state().monitors.clone();
        assert_eq!(monitors.len(), 2);
        assert_eq!(monitors[0], monitors[1]);
    });
}

#[test]
fn a_portal_that_restarts_and_cannot_make_the_monitor_makes_the_setting_unavailable() {
    block_on(async {
        let (desk, conn) = Desk::serve(State::default()).await;
        let mut locks = screen::portal_as(&conn, fake::APP).await.unwrap();
        desk.state().refusal = fake::Refusal::Monitor;
        desk.owner_changed(PORTAL, ":1.50").await;
        assert_eq!(within(locks.next()).await, Some(Screen::Available(false)));
        // and available again when the next portal makes it
        desk.state().refusal = fake::Refusal::Nothing;
        desk.owner_changed(PORTAL, ":1.51").await;
        assert_eq!(within(locks.next()).await, Some(Screen::Available(true)));
    });
}

#[test]
fn a_key_that_left_the_menu_and_came_back_has_a_new_id() {
    let (tray, conn, seen) = serve();
    let mut with_device = menu();
    with_device.insert(0, device("device-7"));
    block_on(tray.update(Look::default(), with_device.clone()));
    let (_, (_, _, items)) = layout(&conn, 0, -1);
    let before = child(&items[0]).0;
    block_on(tray.update(Look::default(), menu()));
    block_on(tray.update(Look::default(), with_device));
    let (_, root) = layout(&conn, 0, -1);
    let after = child(&root.2[0]).0;
    assert_ne!(before, after);
    assert!(!ids(&root).contains(&before));
    click(&conn, before);
    assert_eq!(*seen.lock().unwrap(), []);
    click(&conn, after);
    assert_eq!(
        *seen.lock().unwrap(),
        [Event::Triggered("device-7".to_owned())]
    );
}

#[test]
fn the_autostart_entry_starts_the_app_with_the_flag() {
    let entry = autostart::entry(APP_ID, "usbguard-gui-kde");
    assert!(
        entry.contains("Exec=usbguard-gui-kde --autostart\n"),
        "{entry}"
    );
    let path = autostart::entry_path(APP_ID, None, Some("/home/u".into()));
    assert_eq!(
        path,
        Some(std::path::PathBuf::from(
            "/home/u/.config/autostart/dev.marcosfarias.UsbguardGui.Kde.desktop"
        ))
    );
}

#[test]
fn the_autostart_entry_is_written_and_removed() {
    let dir = std::env::temp_dir().join(format!("usbguard-gui-autostart-{}", std::process::id()));
    let path = dir.join("autostart").join("x.desktop");
    autostart::set_entry(APP_ID, "app", &path, true).unwrap();
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        autostart::entry(APP_ID, "app")
    );
    autostart::set_entry(APP_ID, "app", &path, false).unwrap();
    assert!(!path.exists());
    // removing it again is fine
    autostart::set_entry(APP_ID, "app", &path, false).unwrap();
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_object_path_follows_from_the_app_id() {
    assert_eq!(
        instance::object_path(APP_ID),
        "/dev/marcosfarias/UsbguardGui/Kde"
    );
    assert_eq!(
        instance::object_path("org.example.my-app"),
        "/org/example/my_app"
    );
}

#[test]
fn a_second_launch_raises_the_first_with_its_token() {
    // the Application interface as the first app serves it
    let (a, b) = UnixStream::pair().unwrap();
    let heard = Arc::new(Mutex::new(Vec::new()));
    let report_to = Arc::clone(&heard);
    let application = instance::Application {
        report: Arc::new(move |e| report_to.lock().unwrap().push(e)),
    };
    let server = connection::Builder::unix_stream(a)
        .server(zbus::Guid::generate())
        .p2p()
        .serve_at(instance::object_path(APP_ID), application);
    let peer = connection::Builder::unix_stream(b).p2p();
    let (_server, peer) =
        block_on(async { futures_util::try_join!(server.build(), peer.build()) }).unwrap();
    let data = HashMap::from([("activation-token", zbus::Variant::from("tok-1"))]);
    let () = call(
        &peer,
        &instance::object_path(APP_ID),
        "org.freedesktop.Application",
        "Activate",
        &(data,),
    );
    let () = call(
        &peer,
        &instance::object_path(APP_ID),
        "org.freedesktop.Application",
        "Activate",
        &(HashMap::<&str, zbus::Variant<'_>>::new(),),
    );
    assert_eq!(
        *heard.lock().unwrap(),
        [
            Event::Raise("tok-1".to_owned()),
            Event::Raise(String::new())
        ]
    );
}

#[test]
fn a_launch_for_an_action_asks_the_first_to_do_it_and_raises_no_window() {
    use super::action::Action;
    let (a, b) = UnixStream::pair().unwrap();
    let heard = Arc::new(Mutex::new(Vec::new()));
    let report_to = Arc::clone(&heard);
    let application = instance::Application {
        report: Arc::new(move |e| report_to.lock().unwrap().push(e)),
    };
    let server = connection::Builder::unix_stream(a)
        .server(zbus::Guid::generate())
        .p2p()
        .serve_at(instance::object_path(APP_ID), application);
    let peer = connection::Builder::unix_stream(b).p2p();
    let (_server, peer) =
        block_on(async { futures_util::try_join!(server.build(), peer.build()) }).unwrap();
    let data = HashMap::from([("activation-token", zbus::Variant::from("tok-1"))]);
    for action in Action::ALL {
        block_on(instance::activate(
            &peer,
            APP_ID,
            Some(action),
            &data,
            std::time::Duration::from_secs(60),
        ))
        .unwrap();
    }
    // an action the app does not have is answered and does nothing
    let none: Vec<zbus::Variant<'_>> = Vec::new();
    let () = call(
        &peer,
        &instance::object_path(APP_ID),
        "org.freedesktop.Application",
        "ActivateAction",
        &("erase", none, HashMap::<&str, zbus::Variant<'_>>::new()),
    );
    assert_eq!(
        *heard.lock().unwrap(),
        [
            Event::Action(Action::Protect),
            Event::Action(Action::Lock),
            Event::Action(Action::Pause),
        ]
    );
}

#[test]
fn an_action_is_named_as_the_desktop_file_names_it() {
    use super::action::Action;
    assert_eq!(Action::from_argument("--action=lock"), Some(Action::Lock));
    assert_eq!(Action::from_argument("--action=erase"), None);
    assert_eq!(Action::from_argument("lock"), None);
    for action in Action::ALL {
        assert_eq!(Action::from_name(action.name()), Some(action));
    }
}

#[test]
fn the_background_status_is_one_line_the_portal_takes() {
    assert_eq!(status::line("Protected"), "Protected");
    assert_eq!(status::line("  Paused\nends soon"), "Paused");
    let long = "é".repeat(200);
    let cut = status::line(&long);
    assert_eq!(cut.chars().count(), status::LIMIT);
    assert!(cut.ends_with('…'));
    assert_eq!(status::line(&"a".repeat(status::LIMIT)).chars().count(), 96);

    let (desk, app) = block_on(Desk::serve(State::default()));
    block_on(within(status::set(&app, "Locked"))).unwrap();
    block_on(within(status::set(&app, &long))).unwrap();
    assert_eq!(desk.state().statuses, ["Locked".to_owned(), cut]);
}

#[test]
fn a_launch_before_the_app_is_ready_is_answered_and_reported_once_it_is() {
    // the first app serves the interface as soon as it owns its name, before the desktop thread
    // runs; what a second launch asks in between waits at the gate
    let (a, b) = UnixStream::pair().unwrap();
    let gate = instance::Gate::default();
    let at_gate = gate.clone();
    let application = instance::Application {
        report: Arc::new(move |e| at_gate.report(e)),
    };
    let server = connection::Builder::unix_stream(a)
        .server(zbus::Guid::generate())
        .p2p()
        .serve_at(instance::object_path(APP_ID), application);
    let peer = connection::Builder::unix_stream(b).p2p();
    let (_server, peer) =
        block_on(async { futures_util::try_join!(server.build(), peer.build()) }).unwrap();
    let data = HashMap::from([("activation-token", zbus::Variant::from("early"))]);
    let () = call(
        &peer,
        &instance::object_path(APP_ID),
        "org.freedesktop.Application",
        "Activate",
        &(data,),
    );
    let heard = Arc::new(Mutex::new(Vec::new()));
    let report_to = Arc::clone(&heard);
    let report: Arc<dyn Fn(Event) + Send + Sync> =
        Arc::new(move |e| report_to.lock().unwrap().push(e));
    gate.open(&report);
    assert_eq!(*heard.lock().unwrap(), [Event::Raise("early".to_owned())]);
    let () = call(
        &peer,
        &instance::object_path(APP_ID),
        "org.freedesktop.Application",
        "Activate",
        &(HashMap::<&str, zbus::Variant<'_>>::new(),),
    );
    assert_eq!(heard.lock().unwrap().len(), 2);
}

#[test]
fn a_second_launch_gives_up_on_a_first_that_never_answers() {
    // a peer that never serves the interface: the call is dropped, as zbus does before it serves
    let (a, b) = UnixStream::pair().unwrap();
    let server = connection::Builder::unix_stream(a)
        .server(zbus::Guid::generate())
        .p2p();
    let peer = connection::Builder::unix_stream(b).p2p();
    let (_server, peer) =
        block_on(async { futures_util::try_join!(server.build(), peer.build()) }).unwrap();
    let data = HashMap::new();
    let started = std::time::Instant::now();
    let asked = block_on(instance::activate(
        &peer,
        APP_ID,
        None,
        &data,
        std::time::Duration::from_millis(200),
    ));
    assert!(asked.is_err());
    // a hang guard: the call ends at its own 200 ms limit, however slow the machine
    assert!(started.elapsed() < std::time::Duration::from_secs(60));
}

/// The notification calls keep the signatures and flags they had before the proxies (#283): only
/// asking what the server can do carries `NO_AUTO_START`.
#[test]
fn the_notification_calls_keep_their_flags() {
    let (server, client) = peer();
    let notifications = block_on(NotificationsProxy::new(&client)).unwrap();
    let portal = block_on(PortalNotificationProxy::new(&client)).unwrap();
    let options: HashMap<&str, zbus::Variant<'_>> = HashMap::new();
    let server_at = (NOTIFICATIONS, NOTIFICATIONS_PATH, NOTIFICATIONS);
    let portal_at = (PORTAL, PORTAL_PATH, "org.freedesktop.portal.Notification");
    let seen = [
        record(&server, server_at, notifications.get_capabilities()),
        record(
            &server,
            server_at,
            notifications.notify("a", 0, "", "t", "b", &[], &options, -1),
        ),
        record(&server, server_at, notifications.close_notification(1)),
        record(&server, portal_at, portal.add_notification("k", &options)),
        record(&server, portal_at, portal.remove_notification("k")),
    ];
    let none = Flags::empty();
    assert_eq!(
        named(&seen),
        [
            ("GetCapabilities", "", Flags::NO_AUTO_START),
            ("Notify", "(susssasa{sv}i)", none),
            ("CloseNotification", "u", none),
            ("AddNotification", "(sa{sv})", none),
            ("RemoveNotification", "s", none),
        ]
    );
}

/// The screen lock, status icon, activation and autostart calls keep the signatures and flags they
/// had before the proxies (#283): only the calls that must not start their service carry
/// `NO_AUTO_START`, and `QueryEndResponse` wants no reply.
#[test]
fn the_other_desktop_calls_keep_their_flags() {
    let (server, client) = peer();
    let screen_saver = block_on(ScreenSaverProxy::new(&client)).unwrap();
    let gnome = block_on(GnomeScreenSaverProxy::new(&client)).unwrap();
    let login = block_on(LoginProxy::new(&client)).unwrap();
    let hint = block_on(
        LoginPropertiesProxy::builder(&client)
            .path("/org/freedesktop/login1/session/_1")
            .build(),
    )
    .unwrap();
    let inhibit = block_on(InhibitProxy::new(&client)).unwrap();
    let items = block_on(WatcherProxy::new(&client)).unwrap();
    let properties = block_on(WatcherPropertiesProxy::new(&client)).unwrap();
    let app_path = instance::object_path(APP_ID);
    let app = block_on(ApplicationProxy::new(&client, APP_ID, app_path.as_str())).unwrap();
    let background = block_on(BackgroundProxy::new(&client)).unwrap();
    let options: HashMap<&str, zbus::Variant<'_>> = HashMap::new();
    let session = zbus::ObjectPath::try_from("/x").unwrap();
    let (watcher, watcher_path) = ("org.kde.StatusNotifierWatcher", "/StatusNotifierWatcher");
    let screen_saver_at = (SCREENSAVER, "/org/freedesktop/ScreenSaver", SCREENSAVER);
    let gnome_at = (
        "org.gnome.ScreenSaver",
        "/org/gnome/ScreenSaver",
        "org.gnome.ScreenSaver",
    );
    let login_at = (
        "org.freedesktop.login1",
        "/org/freedesktop/login1",
        "org.freedesktop.login1.Manager",
    );
    let hint_at = (
        "org.freedesktop.login1",
        "/org/freedesktop/login1/session/_1",
        "org.freedesktop.DBus.Properties",
    );
    let inhibit_at = (PORTAL, PORTAL_PATH, "org.freedesktop.portal.Inhibit");
    let properties_at = (watcher, watcher_path, "org.freedesktop.DBus.Properties");
    let app_at = (APP_ID, app_path.as_str(), "org.freedesktop.Application");
    let background_at = (PORTAL, PORTAL_PATH, "org.freedesktop.portal.Background");
    let seen = [
        record(&server, screen_saver_at, screen_saver.get_active()),
        record(&server, gnome_at, gnome.get_active()),
        record(&server, login_at, login.get_session_by_pid(1)),
        record(&server, login_at, login.get_session("1")),
        record(
            &server,
            hint_at,
            hint.get("org.freedesktop.login1.Session", "LockedHint"),
        ),
        record(&server, inhibit_at, inhibit.create_monitor("", &options)),
        record(&server, inhibit_at, inhibit.query_end_response(&session)),
        record(
            &server,
            (watcher, watcher_path, watcher),
            items.register_status_notifier_item(":1.7"),
        ),
        record(
            &server,
            properties_at,
            properties.get(watcher, "IsStatusNotifierHostRegistered"),
        ),
        record(&server, app_at, app.activate(&options)),
        record(&server, app_at, app.activate_action("lock", &[], &options)),
        record(
            &server,
            background_at,
            background.request_background("", &options),
        ),
        record(&server, background_at, background.set_status(&options)),
    ];
    let (none, asking) = (Flags::empty(), Flags::NO_AUTO_START);
    assert_eq!(
        named(&seen),
        [
            ("GetActive", "", asking),
            ("GetActive", "", asking),
            ("GetSessionByPID", "u", asking),
            ("GetSession", "s", asking),
            ("Get", "(ss)", asking),
            ("CreateMonitor", "(sa{sv})", none),
            ("QueryEndResponse", "o", Flags::NO_REPLY_EXPECTED),
            ("RegisterStatusNotifierItem", "s", asking),
            ("Get", "(ss)", asking),
            ("Activate", "a{sv}", none),
            ("ActivateAction", "(sava{sv})", none),
            ("RequestBackground", "(sa{sv})", none),
            ("SetStatus", "a{sv}", none),
        ]
    );
}
