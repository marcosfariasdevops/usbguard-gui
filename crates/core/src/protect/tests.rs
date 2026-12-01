use std::os::unix::net::UnixStream;
use std::sync::{Arc, Mutex};

use futures_executor::block_on;
use zbus::connection;

use super::*;
use crate::daemon::FakeDaemon;
use crate::daemon::{Call, Failure};

/// polkit as a test sets it: yes or no for everyone, and the senders it was asked about.
#[derive(Clone)]
struct FakeAuthority {
    allow: bool,
    asked: Arc<Mutex<Vec<String>>>,
}

impl FakeAuthority {
    fn new(allow: bool) -> Self {
        Self {
            allow,
            asked: Arc::default(),
        }
    }

    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }
}

impl Authority for FakeAuthority {
    fn allows(&self, sender: &str) -> impl Future<Output = Result<bool>> {
        self.asked.lock().unwrap().push(sender.to_owned());
        std::future::ready(Ok(self.allow))
    }
}

impl Reach for FakeDaemon {
    type Daemon = Self;

    fn daemon(&self) -> impl Future<Output = Result<Self>> {
        std::future::ready(Ok(self.clone()))
    }
}

fn inserted(policy: InsertedDevicePolicy) -> Parameter {
    Parameter::InsertedDevicePolicy(policy)
}

fn implicit(target: DeviceTarget) -> Parameter {
    Parameter::ImplicitPolicyTarget(target)
}

fn value(daemon: &FakeDaemon, name: ParameterName) -> Parameter {
    block_on(daemon.get_parameter(name)).unwrap()
}

#[test]
fn only_values_that_tighten_are_protective() {
    use DeviceTarget::{Allow, Block, Reject};
    use InsertedDevicePolicy::{ApplyPolicy, Keep};
    for now in [Allow, Block, Reject] {
        assert!(protective(implicit(Block), now));
        assert!(protective(implicit(Reject), now));
        assert!(!protective(implicit(Allow), now));
        assert!(protective(inserted(InsertedDevicePolicy::Block), now));
        assert!(protective(inserted(InsertedDevicePolicy::Reject), now));
        assert!(!protective(inserted(Keep), now));
    }
    assert!(protective(inserted(ApplyPolicy), Block));
    assert!(protective(inserted(ApplyPolicy), Reject));
    assert!(!protective(inserted(ApplyPolicy), Allow));
}

#[test]
fn ending_paused_needs_no_prompt_and_returns_the_old_value() {
    let daemon = FakeDaemon::new();
    block_on(daemon.set_parameter(implicit(DeviceTarget::Allow))).unwrap();
    let authority = FakeAuthority::new(true);
    let old = block_on(protect(
        &daemon,
        &authority,
        ":1.42",
        implicit(DeviceTarget::Block),
    ));
    assert_eq!(old, Ok(implicit(DeviceTarget::Allow)));
    assert_eq!(
        value(&daemon, ParameterName::ImplicitPolicyTarget),
        implicit(DeviceTarget::Block)
    );
    assert_eq!(authority.asked(), vec![":1.42".to_owned()]);
}

#[test]
fn locking_and_leaving_locked_are_protective_while_unknown_devices_stay_out() {
    let daemon = FakeDaemon::new();
    let authority = FakeAuthority::new(true);
    let locked = block_on(protect(
        &daemon,
        &authority,
        ":1.1",
        inserted(InsertedDevicePolicy::Block),
    ));
    assert_eq!(locked, Ok(inserted(InsertedDevicePolicy::ApplyPolicy)));
    let back = block_on(protect(
        &daemon,
        &authority,
        ":1.1",
        inserted(InsertedDevicePolicy::ApplyPolicy),
    ));
    assert_eq!(back, Ok(inserted(InsertedDevicePolicy::Block)));
}

#[test]
fn loosening_is_refused_before_polkit_is_asked() {
    let daemon = FakeDaemon::new();
    let authority = FakeAuthority::new(true);
    let paused = block_on(protect(
        &daemon,
        &authority,
        ":1.1",
        implicit(DeviceTarget::Allow),
    ));
    assert!(matches!(paused, Err(Error::Refused(_))), "{paused:?}");
    let keep = block_on(protect(
        &daemon,
        &authority,
        ":1.1",
        inserted(InsertedDevicePolicy::Keep),
    ));
    assert!(matches!(keep, Err(Error::Refused(_))), "{keep:?}");
    assert_eq!(authority.asked(), Vec::<String>::new());
    assert_eq!(
        value(&daemon, ParameterName::ImplicitPolicyTarget),
        implicit(DeviceTarget::Block)
    );
}

#[test]
fn leaving_locked_while_paused_is_refused() {
    let daemon = FakeDaemon::new();
    block_on(daemon.set_parameter(implicit(DeviceTarget::Allow))).unwrap();
    block_on(daemon.set_parameter(inserted(InsertedDevicePolicy::Block))).unwrap();
    let authority = FakeAuthority::new(true);
    let result = block_on(protect(
        &daemon,
        &authority,
        ":1.1",
        inserted(InsertedDevicePolicy::ApplyPolicy),
    ));
    assert!(matches!(result, Err(Error::Refused(_))), "{result:?}");
    assert_eq!(
        value(&daemon, ParameterName::InsertedDevicePolicy),
        inserted(InsertedDevicePolicy::Block)
    );
}

#[test]
fn a_caller_polkit_refuses_changes_nothing() {
    let daemon = FakeDaemon::new();
    let authority = FakeAuthority::new(false);
    let result = block_on(protect(
        &daemon,
        &authority,
        ":1.9",
        inserted(InsertedDevicePolicy::Block),
    ));
    assert_eq!(result, Err(Error::NotAuthorized));
    assert_eq!(
        value(&daemon, ParameterName::InsertedDevicePolicy),
        inserted(InsertedDevicePolicy::ApplyPolicy)
    );
}

#[test]
fn a_daemon_that_is_gone_is_reported() {
    let daemon = FakeDaemon::new();
    daemon.fail_next(Call::SetParameter, Failure::DaemonVanished);
    let authority = FakeAuthority::new(true);
    let result = block_on(protect(
        &daemon,
        &authority,
        ":1.1",
        implicit(DeviceTarget::Block),
    ));
    assert_eq!(result, Err(Error::NotRunning));
}

/// Serves the helper's interface, backed by `daemon` and `authority`, on a socket pair; returns
/// the client end and the activity the service reported.
fn serve(daemon: &FakeDaemon, authority: FakeAuthority) -> (Connection, Arc<Mutex<Vec<bool>>>) {
    let activity = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&activity);
    let service = Service::new(daemon.clone(), authority, move |busy| {
        seen.lock().unwrap().push(busy);
    });
    let (server_end, client_end) = UnixStream::pair().unwrap();
    let server = connection::Builder::unix_stream(server_end)
        .server(zbus::Guid::generate())
        .p2p()
        .serve_at(OBJECT_PATH, service);
    let client = connection::Builder::unix_stream(client_end).p2p();
    let (server, client) =
        block_on(async { futures_util::try_join!(server.build(), client.build()) }).unwrap();
    // The server connection serves for as long as it lives.
    std::mem::forget(server);
    (client, activity)
}

#[test]
fn the_app_sets_a_protective_value_through_the_bus() {
    let daemon = FakeDaemon::new();
    block_on(daemon.set_parameter(implicit(DeviceTarget::Allow))).unwrap();
    let (conn, activity) = serve(&daemon, FakeAuthority::new(true));
    let old = block_on(set(&conn, implicit(DeviceTarget::Block)));
    assert_eq!(old, Ok(implicit(DeviceTarget::Allow)));
    assert_eq!(
        value(&daemon, ParameterName::ImplicitPolicyTarget),
        implicit(DeviceTarget::Block)
    );
    assert_eq!(*activity.lock().unwrap(), vec![true, false]);
}

#[test]
fn the_bus_carries_refusals_as_typed_errors() {
    let daemon = FakeDaemon::new();
    let (conn, _) = serve(&daemon, FakeAuthority::new(true));
    let loosen = block_on(set(&conn, implicit(DeviceTarget::Allow)));
    assert!(matches!(loosen, Err(Error::Refused(_))), "{loosen:?}");
    let (denied, _) = serve(&daemon, FakeAuthority::new(false));
    assert_eq!(
        block_on(set(&denied, inserted(InsertedDevicePolicy::Block))),
        Err(Error::NotAuthorized)
    );
}
