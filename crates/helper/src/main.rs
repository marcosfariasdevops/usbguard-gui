//! `usbguard-gui-helper`: sets `USBGuard`'s two parameters to protective values, and blocks a
//! connected device the policy would not let in, for the active session without a password prompt
//! (ADR 0007, ADR 0011); and applies a whole rule change behind one password prompt (ADR 0015).
//! The rules and the D-Bus interface are in `usbguard_gui_core::protect`; this file only puts them
//! on the system bus.
//!
//! The system bus starts it as root on the first call (through systemd where there is one) and it
//! exits after a minute with no call, so nothing runs while nobody uses it.

use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use futures_executor::block_on;
use usbguard_gui_core::daemon::{DBusDaemon, Result};
use usbguard_gui_core::protect::{
    BUS_NAME, CONFIG_PATH, Configured, OBJECT_PATH, Polkit, Reach, Service,
};
use zbus::{Connection, connection};

/// How long the helper waits for another call before it exits.
const IDLE: Duration = Duration::from_secs(60);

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
            .serve_at(OBJECT_PATH, Service::new(SystemDaemon, polkit, activity))
            .build()
            .await
    })
}

fn main() -> ExitCode {
    let started = Instant::now();
    let since = move || started.elapsed().as_secs();
    let busy = Arc::new(AtomicUsize::new(0));
    let last = Arc::new(AtomicU64::new(0));
    let (busy_call, last_call) = (Arc::clone(&busy), Arc::clone(&last));
    let served = serve(move |starting| {
        if starting {
            busy_call.fetch_add(1, Ordering::SeqCst);
        } else {
            busy_call.fetch_sub(1, Ordering::SeqCst);
        }
        last_call.store(since(), Ordering::SeqCst);
    });
    // why: the connection serves for as long as it lives, so it is kept until the helper exits
    let _conn = match served {
        Ok(conn) => conn,
        Err(error) => {
            eprintln!("error: cannot serve {BUS_NAME} on the system bus: {error}");
            return ExitCode::FAILURE;
        }
    };
    loop {
        thread::sleep(Duration::from_secs(5));
        let quiet = since().saturating_sub(last.load(Ordering::SeqCst));
        if busy.load(Ordering::SeqCst) == 0 && quiet >= IDLE.as_secs() {
            return ExitCode::SUCCESS;
        }
    }
}
