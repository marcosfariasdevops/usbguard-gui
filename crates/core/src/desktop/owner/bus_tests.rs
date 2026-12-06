//! The guard (ADR 0008) on a private bus, a `dbus-daemon` of the test's own (the dev box has one),
//! never the user's session bus: a process that does not own the name sends a signal straight to the
//! app's unique name, the name changes owner, and a process forges the bus's `NameOwnerChanged`.
//!
//! Each test also reads zbus's own signal stream for the name (`Proxy::receive_signal`), which
//! zbus 6.6 filters by the name's owner as well. That is what ADR 0028's row for this module
//! measured: zbus drops all three, but its stream carries no change of owner, which every user of
//! [`follow`] acts on, so the module stays. A zbus that stops dropping one fails here.

use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use futures_executor::block_on;
use futures_util::StreamExt;
use futures_util::stream::BoxStream;
use zbus::{Connection, Proxy, connection};

use super::*;
use crate::desktop::within;

const SCREENSAVER: &str = "org.freedesktop.ScreenSaver";
const SCREENSAVER_PATH: &str = "/org/freedesktop/ScreenSaver";
const ACTIVE_CHANGED: &str = "ActiveChanged";
/// How long a test waits for a signal that should come: far longer than a loaded host needs
/// (#309). The wait ends as soon as the signal is there, so only a failing test takes this long.
const WAIT: Duration = Duration::from_secs(60);

/// A bus for one test, with no service to activate and nothing of the machine's configuration:
/// any connection may own any name. Stopped and removed when dropped.
struct Bus {
    daemon: Child,
    address: String,
    dir: PathBuf,
}

impl Bus {
    fn start() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "usbguard-gui-owner-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        // why: a directory left by a run that was killed may be there; there may be none
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let config = dir.join("bus.conf");
        std::fs::write(
            &config,
            format!(
                r#"<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <type>session</type>
  <listen>unix:dir={}</listen>
  <policy context="default">
    <allow send_destination="*" eavesdrop="true"/>
    <allow eavesdrop="true"/>
    <allow own="*"/>
  </policy>
</busconfig>
"#,
                dir.display()
            ),
        )
        .unwrap();
        let mut daemon = Command::new("dbus-daemon")
            .arg(format!("--config-file={}", config.display()))
            .args(["--nofork", "--print-address=1"])
            .stdout(Stdio::piped())
            .spawn()
            .expect("dbus-daemon, which the dev box has");
        let mut address = String::new();
        let out = daemon.stdout.take().expect("its address");
        BufReader::new(out).read_line(&mut address).unwrap();
        Self {
            daemon,
            address: address.trim().to_owned(),
            dir,
        }
    }

    fn connect(&self) -> Connection {
        block_on(connection::Builder::address(self.address.as_str()).build()).unwrap()
    }
}

impl Drop for Bus {
    fn drop(&mut self) {
        // why: the daemon may have ended already; either way it is gone afterwards
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn unique(conn: &Connection) -> String {
    conn.unique_name()
        .expect("a bus connection has a name")
        .to_string()
}

/// Sends `ActiveChanged(locked)` from `from`, to `to` alone or broadcast, and waits until the bus has
/// passed it on: the bus answers `from`'s next call after it dispatched what `from` sent before.
fn active_changed(from: &Connection, to: Option<&str>, locked: bool) {
    block_on(async {
        let message = zbus::Message::signal(SCREENSAVER_PATH, SCREENSAVER, ACTIVE_CHANGED);
        let message = match to {
            Some(to) => message.destination(to),
            None => message,
        };
        from.send(&message.build(&(locked,)).unwrap())
            .await
            .unwrap();
        settle(from).await;
    });
}

/// A call from `conn` to the bus and its answer.
async fn settle(conn: &Connection) {
    zbus::fdo::DBusProxy::new(conn)
        .await
        .unwrap()
        .get_id()
        .await
        .unwrap();
}

/// What zbus's own stream gives: the `ActiveChanged` of the screen saver, through a proxy of its
/// well-known name.
fn zbus_stream(app: &Connection) -> BoxStream<'static, bool> {
    block_on(async {
        let proxy = Proxy::new(app, SCREENSAVER, SCREENSAVER_PATH, SCREENSAVER)
            .await
            .unwrap();
        proxy
            .receive_signal(ACTIVE_CHANGED)
            .await
            .unwrap()
            .filter_map(|message| std::future::ready(message.body().deserialize::<bool>().ok()))
            .boxed()
    })
}

/// What the guard here gives, as `screen` follows the screen saver: the lock changes it believes.
fn guarded_stream(app: &Connection) -> BoxStream<'static, bool> {
    block_on(async {
        let rule = rule(SCREENSAVER, SCREENSAVER, Some(ACTIVE_CHANGED)).unwrap();
        follow(app, SCREENSAVER, rule)
            .await
            .unwrap()
            .filter_map(|guarded| {
                std::future::ready(match guarded {
                    Guarded::Signal(message) => message.body().deserialize::<bool>().ok(),
                    Guarded::Owner(_) => None,
                })
            })
            .boxed()
    })
}

/// The next lock change `stream` gives, waiting up to [`WAIT`].
fn next(stream: &mut BoxStream<'static, bool>) -> Option<bool> {
    block_on(within(WAIT, stream.next())).flatten()
}

/// A bus with the screen saver's name owned, the app's connection and a stranger's.
fn session() -> (Bus, Connection, Connection, Connection) {
    let bus = Bus::start();
    let owner = bus.connect();
    block_on(owner.request_name(SCREENSAVER)).unwrap();
    let (app, stranger) = (bus.connect(), bus.connect());
    (bus, owner, app, stranger)
}

#[test]
fn a_signal_sent_straight_to_the_app_by_another_process_is_dropped() {
    let (_bus, owner, app, stranger) = session();
    let mut zbus = zbus_stream(&app);
    let mut guarded = guarded_stream(&app);
    let to = unique(&app);
    active_changed(&stranger, Some(&to), true);
    active_changed(&stranger, None, true);
    active_changed(&owner, None, false);
    assert_eq!(
        next(&mut zbus),
        Some(false),
        "zbus took the stranger's signal"
    );
    assert_eq!(
        next(&mut guarded),
        Some(false),
        "the guard took the stranger's signal"
    );
}

#[test]
fn a_name_that_changes_owner_is_believed_from_its_new_owner_only() {
    let (bus, first, app, _) = session();
    let second = bus.connect();
    let mut zbus = zbus_stream(&app);
    let mut guarded = guarded_stream(&app);
    let to = unique(&app);
    active_changed(&first, None, true);
    assert_eq!(next(&mut zbus), Some(true));
    assert_eq!(next(&mut guarded), Some(true));
    block_on(async {
        first.release_name(SCREENSAVER).await.unwrap();
        second.request_name(SCREENSAVER).await.unwrap();
    });
    // the owner before is any other process now
    active_changed(&first, Some(&to), true);
    active_changed(&first, None, true);
    active_changed(&second, None, false);
    assert_eq!(
        next(&mut zbus),
        Some(false),
        "zbus took the old owner's signal"
    );
    assert_eq!(
        next(&mut guarded),
        Some(false),
        "the guard took the old owner's signal"
    );
}

#[test]
fn a_forged_change_of_owner_is_not_believed() {
    let (_bus, owner, app, stranger) = session();
    let mut zbus = zbus_stream(&app);
    let mut guarded = guarded_stream(&app);
    let mut everything = zbus::MessageStream::from(&app);
    let to = unique(&app);
    // the bus's own signal, but sent by the stranger, straight to the app, naming itself the owner
    block_on(async {
        let forged = zbus::Message::signal(
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "NameOwnerChanged",
        )
        .destination(to.as_str())
        .build(&(SCREENSAVER, unique(&owner), unique(&stranger)))
        .unwrap();
        stranger.send(&forged).await.unwrap();
        settle(&stranger).await;
    });
    // the control: the bus delivered the forgery, so the app had it to believe or not
    let from_stranger = Some(unique(&stranger));
    let delivered = block_on(within(WAIT, async {
        while let Some(Ok(message)) = everything.next().await {
            let header = message.header();
            if header
                .member()
                .is_some_and(|m| m.as_str() == "NameOwnerChanged")
                && header.sender().map(ToString::to_string) == from_stranger
            {
                return true;
            }
        }
        false
    }));
    assert_eq!(delivered, Some(true), "the bus did not deliver the forgery");
    active_changed(&stranger, Some(&to), true);
    active_changed(&owner, None, false);
    assert_eq!(
        next(&mut guarded),
        Some(false),
        "the guard believed a forged owner"
    );
    // zbus 6 reads `sender='org.freedesktop.DBus'` in a match rule as the bus's own unique name,
    // so a `NameOwnerChanged` from anyone else never reaches its stream's owner tracking
    assert_eq!(next(&mut zbus), Some(false), "zbus believed a forged owner");
}
