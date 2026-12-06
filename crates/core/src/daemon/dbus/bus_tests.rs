//! The client on a private bus (a `dbus-daemon` of the test's own, which the dev box has) where
//! `org.usbguard1` is activatable but has no owner, as on a machine where `usbguard-dbus` is
//! installed and stopped. Activating it would start the daemon with an empty policy and block every
//! device, the keyboard included (ADR 0004), so nothing the client does may: not the checks, not
//! building the proxies, not subscribing to their signals, not a call.

use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use futures_executor::block_on;
use zbus::connection;

use super::*;
use crate::rule::parse_rule;

/// How long the test's bus lets an activated service start before it kills it. On a loaded host
/// the bus may need seconds to start even `touch` (#309), so the limit is far above any load.
const START_TIMEOUT: Duration = Duration::from_secs(120);

/// A bus for one test whose only service is an `org.usbguard1` that, when activated, leaves a mark
/// and exits. Stopped and removed when dropped.
struct Bus {
    daemon: Child,
    address: String,
    dir: PathBuf,
}

impl Bus {
    fn start() -> Self {
        let dir =
            std::env::temp_dir().join(format!("usbguard-gui-activation-{}", std::process::id()));
        // why: a directory left by a run that was killed may hold a stale mark; there may be none
        let _ = std::fs::remove_dir_all(&dir);
        let services = dir.join("services");
        std::fs::create_dir_all(&services).unwrap();
        let mark = dir.join("activated");
        std::fs::write(
            services.join("org.usbguard1.service"),
            format!(
                "[D-BUS Service]\nName=org.usbguard1\nExec=/usr/bin/touch {}\n",
                mark.display()
            ),
        )
        .unwrap();
        let config = dir.join("bus.conf");
        std::fs::write(
            &config,
            format!(
                r#"<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <type>session</type>
  <listen>unix:dir={}</listen>
  <servicedir>{}</servicedir>
  <limit name="service_start_timeout">{START_TIMEOUT_MS}</limit>
  <policy context="default">
    <allow send_destination="*" eavesdrop="true"/>
    <allow eavesdrop="true"/>
    <allow own="*"/>
  </policy>
</busconfig>
"#,
                dir.display(),
                services.display(),
                START_TIMEOUT_MS = START_TIMEOUT.as_millis()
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

    /// Whether `org.usbguard1` was activated, waiting up to `time` for the mark.
    fn activated_within(&self, time: Duration) -> bool {
        let start = Instant::now();
        loop {
            if self.dir.join("activated").exists() {
                return true;
            }
            if start.elapsed() >= time {
                return false;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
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

#[test]
fn nothing_the_client_does_starts_a_stopped_daemon() {
    let bus = Bus::start();
    let conn = bus.connect();
    block_on(async {
        assert_eq!(
            DBusDaemon::availability(&conn).await,
            Ok(Availability::Stopped)
        );
        assert_eq!(
            DBusDaemon::connect(conn.clone()).await.err(),
            Some(Error::NotRunning)
        );
        let _owner = owner_events(&conn).await.unwrap();

        // Past the owner check, as when the daemon stops between two calls: the proxies, their
        // signal streams, the compatibility check and every method.
        let daemon = DBusDaemon::over(conn.clone(), true).await.unwrap();
        let _events = daemon.events().await.unwrap();
        assert_eq!(daemon.verify().await, Err(Error::NotRunning));
        let any = parse_rule("allow").unwrap();
        assert_eq!(
            daemon.list_devices(&parse_rule("match").unwrap()).await,
            Err(Error::NotRunning)
        );
        assert_eq!(daemon.list_rules(None).await, Err(Error::NotRunning));
        assert_eq!(
            daemon
                .get_parameter(ParameterName::InsertedDevicePolicy)
                .await,
            Err(Error::NotRunning)
        );
        assert_eq!(
            daemon
                .apply_device_policy(DeviceHandle(1), DeviceTarget::Allow, false)
                .await,
            Err(Error::NotRunning)
        );
        assert_eq!(
            daemon.append_rule(&any, Position::Last, true).await,
            Err(Error::NotRunning)
        );
        assert_eq!(daemon.remove_rule(RuleId(1)).await, Err(Error::NotRunning));
        let value = Parameter::parse(ParameterName::InsertedDevicePolicy, "apply-policy").unwrap();
        assert_eq!(daemon.set_parameter(value).await, Err(Error::NotRunning));
    });
    assert!(
        !bus.activated_within(Duration::from_millis(300)),
        "the client started org.usbguard1"
    );
    // The control: a call without NO_AUTO_START does start it, so the check above can fail. The
    // call is sent and its answer not waited for: the service never takes the name, so the bus
    // answers only when its start timeout is over. The mark is waited for as long as the bus lets
    // the service start, and the wait ends as soon as the mark is there (#309).
    let call = zbus::Message::method_call("/org/usbguard1", "getParameter")
        .destination(SERVICE)
        .interface(SERVICE)
        .build(&("InsertedDevicePolicy",))
        .unwrap();
    block_on(conn.send(&call)).unwrap();
    assert!(
        bus.activated_within(START_TIMEOUT),
        "the bus does not activate org.usbguard1, so the test proves nothing"
    );
}
