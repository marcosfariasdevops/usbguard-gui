//! `usbguard-gui-helper`: sets `USBGuard`'s two parameters to protective values, and blocks a
//! connected device the policy would not let in, for the active session without a password prompt
//! (ADR 0007, ADR 0011); applies a whole rule change behind one password prompt (ADR 0015); and
//! keeps the machine's saved presets in `/var/lib/usbguard-gui/presets`, making that directory
//! itself when systemd's `StateDirectory` did not (ADR 0020).
//! The rules and the D-Bus interface are in `usbguard_gui_core::protect`; this file only puts them
//! on the system bus.
//!
//! The system bus starts it as root on the first call (through systemd where there is one) and it
//! exits after a minute with no call, so nothing runs while nobody uses it. Before it exits it
//! gives up its bus name and serves the calls that were already on their way
//! (`usbguard_gui_core::protect::Idle`), so the bus starts a new helper for the next call instead
//! of handing it to one that is leaving.

use std::ffi::OsStr;
use std::io;
use std::os::linux::net::SocketAddrExt;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::net::{SocketAddr, UnixDatagram};
use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use futures_executor::block_on;
use usbguard_gui_core::daemon::{DBusDaemon, Result};
use usbguard_gui_core::presets::PresetStore;
use usbguard_gui_core::protect::{
    BUS_NAME, CONFIG_PATH, Calls, Configured, Idle, OBJECT_PATH, Polkit, Reach, Service, Step,
};
use zbus::{Connection, connection};

/// How long the helper waits for another call before it exits.
const IDLE: Duration = Duration::from_secs(60);
/// How often it looks at its calls while it holds the bus name.
const LOOK: Duration = Duration::from_secs(5);
/// How often it looks once it has released the name. This assumes that a call the bus delivered
/// before the release reaches the top of its method, where it is counted, within this time: the
/// reply to the release and the call are handled by different tasks, so nothing orders the two,
/// and a call that took longer to start would be cut off by the exit.
const SETTLE: Duration = Duration::from_secs(1);

/// `usbguard-dbus` on the system bus, connected anew for each call.
struct SystemDaemon;

impl Reach for SystemDaemon {
    type Daemon = DBusDaemon;

    async fn daemon(&self) -> Result<DBusDaemon> {
        DBusDaemon::connect_system().await
    }

    fn configured(&self) -> Configured {
        Configured::read(Path::new(CONFIG_PATH))
    }
}

fn serve(activity: impl Fn(bool) + Send + Sync + 'static) -> zbus::Result<Connection> {
    block_on(async {
        let polkit = Polkit::new(Connection::system().await?);
        connection::Builder::system()
            .name(BUS_NAME)
            .serve_at(
                OBJECT_PATH,
                Service::new(SystemDaemon, polkit, activity).with_store(PresetStore::system()),
            )
            .build()
            .await
    })
}

/// Tells the service manager at `socket` (`NOTIFY_SOCKET`, a path or `@` and an abstract name)
/// that the helper is stopping.
fn notify_stopping(socket: &OsStr) -> io::Result<()> {
    let datagram = UnixDatagram::unbound()?;
    let message = b"STOPPING=1";
    match socket.as_bytes().strip_prefix(b"@") {
        Some(name) => {
            datagram.send_to_addr(message, &SocketAddr::from_abstract_name(name)?)?;
        }
        None => {
            datagram.send_to(message, socket)?;
        }
    }
    Ok(())
}

/// Gives up the bus name, so the bus starts a new helper for the next call. systemd stops a
/// `Type=dbus` service whose name is gone, so it is told first that the helper is stopping: it
/// then waits for the exit instead of sending SIGTERM, and starts the helper anew for a call made
/// meanwhile.
fn release(conn: &Connection) {
    if let Some(socket) = std::env::var_os("NOTIFY_SOCKET")
        && let Err(error) = notify_stopping(&socket)
    {
        eprintln!("warning: cannot tell the service manager the helper is stopping: {error}");
    }
    if let Err(error) = block_on(conn.release_name(BUS_NAME)) {
        eprintln!("warning: cannot release {BUS_NAME}: {error}");
    }
}

fn main() -> ExitCode {
    let started = Instant::now();
    let calls = Arc::new(Calls::new());
    let counted = Arc::clone(&calls);
    // why: the connection serves for as long as it lives, so it is kept until the helper exits
    let conn = match serve(move |starting| counted.note(starting)) {
        Ok(conn) => conn,
        Err(error) => {
            eprintln!("error: cannot serve {BUS_NAME} on the system bus: {error}");
            return ExitCode::FAILURE;
        }
    };
    let mut idle = Idle::new(IDLE, started.elapsed());
    let mut pause = LOOK;
    loop {
        thread::sleep(pause);
        match idle.step(&calls, started.elapsed()) {
            Step::Wait => {}
            Step::Release => {
                release(&conn);
                pause = SETTLE;
            }
            Step::Exit => return ExitCode::SUCCESS,
        }
    }
}
