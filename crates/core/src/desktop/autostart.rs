//! Starting with the session (#15): an XDG autostart entry for the native packages, the Background
//! portal in the Flatpak, where `~/.config/autostart` is out of reach (ADR 0005). Either starts
//! the app with [`FLAG`], which keeps it in the tray when the settings say so.

use std::collections::HashMap;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use zbus::proxy::MethodFlags;
use zbus::{Connection, OwnedObjectPath, Variant};

use crate::about;
use crate::daemon::call_on;

/// The argument an autostarted app gets.
pub const FLAG: &str = "--autostart";

/// The autostart entry's path: `config_home/autostart/<app_id>.desktop`, `config_home` being
/// `XDG_CONFIG_HOME` when absolute, else `home/.config`.
#[must_use]
pub fn entry_path(
    app_id: &str,
    config_home: Option<OsString>,
    home: Option<OsString>,
) -> Option<PathBuf> {
    let base = config_home
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            home.map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .map(|h| h.join(".config"))
        })?;
    Some(base.join("autostart").join(format!("{app_id}.desktop")))
}

/// The autostart entry: the app's own desktop entry, with the icon `app_id`, its program `binary`
/// started with [`FLAG`].
#[must_use]
pub fn entry(app_id: &str, binary: &str) -> String {
    format!(
        "[Desktop Entry]\nType=Application\nName={}\nExec={binary} {FLAG}\nIcon={app_id}\nTerminal=false\nNoDisplay=true\nX-GNOME-Autostart-enabled=true\n",
        about::TITLE,
    )
}

/// Writes or removes the autostart entry of `app_id` (its program `binary`) at `path`; removing one
/// that is not there is fine.
///
/// # Errors
/// The system's message when the file cannot be written or removed.
pub fn set_entry(app_id: &str, binary: &str, path: &Path, on: bool) -> Result<(), String> {
    let fail = |e: io::Error| format!("{}: {e}", path.display());
    if on {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(fail)?;
        }
        fs::write(path, entry(app_id, binary)).map_err(fail)
    } else {
        match fs::remove_file(path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(fail(e)),
            _ => Ok(()),
        }
    }
}

/// Asks the Background portal to start the app's program `binary` with the session, or not. The portal asks the user
/// once; the answer arrives later and is not waited for.
///
/// # Errors
/// The portal's error.
pub async fn request_background(conn: &Connection, binary: &str, on: bool) -> Result<(), String> {
    let commandline = vec![binary.to_owned(), FLAG.to_owned()];
    let options: HashMap<&str, Variant<'_>> = HashMap::from([
        ("handle_token", Variant::from("usbguard_gui_autostart")),
        ("autostart", Variant::from(on)),
        ("commandline", Variant::from(commandline)),
        ("dbus-activatable", Variant::from(false)),
    ]);
    let request: crate::daemon::Result<OwnedObjectPath> = call_on(
        conn,
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.Background",
        "RequestBackground",
        MethodFlags::empty(),
        &("", options),
    )
    .await;
    request.map(|_| ()).map_err(|e| e.to_string())
}

/// Starts the app `app_id` (its program `binary`) with the session or stops, the way this build can: the portal in the
/// Flatpak, the entry otherwise. Blocks on the portal call; run it off the GUI thread.
///
/// # Errors
/// What went wrong, in the system's words.
pub fn apply(app_id: &str, binary: &str, on: bool) -> Result<(), String> {
    if super::sandboxed() {
        futures_executor::block_on(async {
            let conn = Connection::session().await.map_err(|e| e.to_string())?;
            request_background(&conn, binary, on).await
        })
    } else {
        let path = entry_path(
            app_id,
            std::env::var_os("XDG_CONFIG_HOME"),
            std::env::var_os("HOME"),
        )
        .ok_or_else(|| "no home directory".to_owned())?;
        set_entry(app_id, binary, &path, on)
    }
}
