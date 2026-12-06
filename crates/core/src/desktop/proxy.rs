//! Typed proxies of the desktop services `desktop` calls (ADR 0008).
//!
//! `no_autostart` is on the calls that must not start their service: asking the notification
//! server what it can do, the screen savers and logind whether the screen is locked, and the status icon
//! watcher whether a host draws items, and giving the watcher the item, which is for a watcher
//! that already runs. The other calls have no flag, as the services' own clients call them. The tests in `tests.rs` hold every method
//! to its flags.
//!
//! The interfaces are declared without properties (the watcher's one property is read with
//! `Get`, under `no_autostart`), so building a proxy sends nothing.

use std::collections::HashMap;

use zbus::{ObjectPath, OwnedObjectPath, OwnedVariant, Variant, proxy};

#[proxy(
    interface = "org.freedesktop.Notifications",
    default_service = "org.freedesktop.Notifications",
    default_path = "/org/freedesktop/Notifications"
)]
pub(super) trait Notifications {
    #[zbus(no_autostart)]
    fn get_capabilities(&self) -> zbus::Result<Vec<String>>;

    // why: the method's arguments are the specification's
    #[expect(
        clippy::too_many_arguments,
        reason = "the specification fixes this signature"
    )]
    fn notify(
        &self,
        app_name: &str,
        replaces_id: u32,
        app_icon: &str,
        summary: &str,
        body: &str,
        actions: &[String],
        hints: &HashMap<&str, Variant<'_>>,
        expire_timeout: i32,
    ) -> zbus::Result<u32>;

    fn close_notification(&self, id: u32) -> zbus::Result<()>;
}

#[proxy(
    interface = "org.freedesktop.portal.Notification",
    default_service = "org.freedesktop.portal.Desktop",
    default_path = "/org/freedesktop/portal/desktop"
)]
pub(super) trait PortalNotification {
    fn add_notification(
        &self,
        id: &str,
        notification: &HashMap<&str, Variant<'_>>,
    ) -> zbus::Result<()>;

    fn remove_notification(&self, id: &str) -> zbus::Result<()>;
}

#[proxy(
    interface = "org.freedesktop.ScreenSaver",
    default_service = "org.freedesktop.ScreenSaver",
    default_path = "/org/freedesktop/ScreenSaver"
)]
pub(super) trait ScreenSaver {
    #[zbus(no_autostart)]
    fn get_active(&self) -> zbus::Result<bool>;
}

/// GNOME's screen saver, served by gnome-shell (ADR 0029).
#[proxy(
    interface = "org.gnome.ScreenSaver",
    default_service = "org.gnome.ScreenSaver",
    default_path = "/org/gnome/ScreenSaver"
)]
pub(super) trait GnomeScreenSaver {
    #[zbus(no_autostart)]
    fn get_active(&self) -> zbus::Result<bool>;
}

/// logind's manager, on the system bus (ADR 0029): the path of this process's session.
#[proxy(
    interface = "org.freedesktop.login1.Manager",
    default_service = "org.freedesktop.login1",
    default_path = "/org/freedesktop/login1"
)]
pub(super) trait Login {
    #[zbus(no_autostart, name = "GetSessionByPID")]
    fn get_session_by_pid(&self, pid: u32) -> zbus::Result<OwnedObjectPath>;

    #[zbus(no_autostart)]
    fn get_session(&self, id: &str) -> zbus::Result<OwnedObjectPath>;
}

/// The properties of a logind session, read one at a time at the session's path, which the proxy
/// is built with.
#[proxy(
    interface = "org.freedesktop.DBus.Properties",
    default_service = "org.freedesktop.login1"
)]
pub(super) trait LoginProperties {
    #[zbus(no_autostart)]
    fn get(&self, interface_name: &str, property_name: &str) -> zbus::Result<OwnedVariant>;
}

#[proxy(
    interface = "org.freedesktop.portal.Inhibit",
    default_service = "org.freedesktop.portal.Desktop",
    default_path = "/org/freedesktop/portal/desktop"
)]
pub(super) trait Inhibit {
    fn create_monitor(
        &self,
        window: &str,
        options: &HashMap<&str, Variant<'_>>,
    ) -> zbus::Result<OwnedObjectPath>;

    #[zbus(no_reply)]
    fn query_end_response(&self, session_handle: &ObjectPath<'_>) -> zbus::Result<()>;
}

#[proxy(
    interface = "org.kde.StatusNotifierWatcher",
    default_service = "org.kde.StatusNotifierWatcher",
    default_path = "/StatusNotifierWatcher"
)]
pub(super) trait Watcher {
    #[zbus(no_autostart)]
    fn register_status_notifier_item(&self, service: &str) -> zbus::Result<()>;
}

/// The watcher's properties, read one at a time. zbus's own property getters would not carry
/// `no_autostart`.
#[proxy(
    interface = "org.freedesktop.DBus.Properties",
    default_service = "org.kde.StatusNotifierWatcher",
    default_path = "/StatusNotifierWatcher"
)]
pub(super) trait WatcherProperties {
    #[zbus(no_autostart)]
    fn get(&self, interface_name: &str, property_name: &str) -> zbus::Result<OwnedVariant>;
}

/// `org.freedesktop.Application` on another run of the app, at the name and path of its id.
#[proxy(interface = "org.freedesktop.Application")]
pub(super) trait Application {
    fn activate(&self, platform_data: &HashMap<&str, Variant<'_>>) -> zbus::Result<()>;

    fn activate_action(
        &self,
        action_name: &str,
        parameter: &[Variant<'_>],
        platform_data: &HashMap<&str, Variant<'_>>,
    ) -> zbus::Result<()>;
}

#[proxy(
    interface = "org.freedesktop.portal.Background",
    default_service = "org.freedesktop.portal.Desktop",
    default_path = "/org/freedesktop/portal/desktop"
)]
pub(super) trait Background {
    fn request_background(
        &self,
        parent_window: &str,
        options: &HashMap<&str, Variant<'_>>,
    ) -> zbus::Result<OwnedObjectPath>;

    fn set_status(&self, options: &HashMap<&str, Variant<'_>>) -> zbus::Result<()>;
}
