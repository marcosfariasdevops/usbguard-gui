//! The background name on a private bus: a `dbus-daemon` of the test's own (the dev box has one),
//! never the user's session bus.

use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use futures_executor::block_on;
use zbus::connection;

use super::*;
use crate::desktop::within;

/// How long a test waits for a name that should come: far longer than a loaded host needs (#309).
/// The wait ends as soon as the name is there, so only a failing test takes this long.
const WAIT: Duration = Duration::from_secs(60);

/// A session bus for one test, stopped when dropped.
struct Bus {
    daemon: Child,
    address: String,
}

impl Bus {
    fn start() -> Self {
        let mut daemon = Command::new("dbus-daemon")
            .args(["--session", "--nofork", "--print-address=1"])
            .stdout(Stdio::piped())
            .spawn()
            .expect("dbus-daemon, which the dev box has");
        let mut address = String::new();
        let out = daemon.stdout.take().expect("its address");
        BufReader::new(out).read_line(&mut address).unwrap();
        Self {
            daemon,
            address: address.trim().to_owned(),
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
    }
}

fn queued(hold: Hold) -> Queued {
    match hold {
        Hold::Queued(queued) => *queued,
        Hold::Held(_) => panic!("held, not queued"),
        Hold::Alone => panic!("alone, not queued"),
    }
}

#[test]
fn the_first_holds_the_name_and_the_next_in_the_queue_takes_it_when_the_first_quits() {
    let bus = Bus::start();
    let Hold::Held(first) = block_on(request_on(bus.connect(), NAME)) else {
        panic!("the first app does not hold the name");
    };
    let mut second = queued(block_on(request_on(bus.connect(), NAME)));
    let mut third = queued(block_on(request_on(bus.connect(), NAME)));

    // nobody takes it while its owner runs
    let early = block_on(within(Duration::from_millis(200), second.acquired()));
    assert_eq!(early, None, "the name was taken from its owner");

    block_on(first.close()).unwrap();
    let acquired = block_on(within(WAIT, second.acquired()));
    assert_eq!(
        acquired,
        Some(true),
        "the next in the queue was not given the name"
    );
    // the third waits on: the name went to one app only
    let third_early = block_on(within(Duration::from_millis(200), third.acquired()));
    assert_eq!(third_early, None);

    // and gets it in turn
    block_on(second.into_connection().close()).unwrap();
    let acquired = block_on(within(WAIT, third.acquired()));
    assert_eq!(acquired, Some(true));
}

#[test]
fn a_name_acquired_from_anyone_but_the_bus_is_not_believed() {
    let bus = Bus::start();
    let Hold::Held(_first) = block_on(request_on(bus.connect(), NAME)) else {
        panic!("the first app does not hold the name");
    };
    let mut second = queued(block_on(request_on(bus.connect(), NAME)));
    let forger = bus.connect();
    let target = second.conn.unique_name().unwrap().to_owned();
    block_on(forger.emit_signal(Some(target), BUS_PATH, BUS, "NameAcquired", &(NAME,))).unwrap();
    let acquired = block_on(within(Duration::from_millis(300), second.acquired()));
    assert_eq!(acquired, None, "a forged NameAcquired was believed");
}
