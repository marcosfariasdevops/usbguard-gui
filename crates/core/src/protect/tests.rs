use std::os::unix::net::UnixStream;
use std::sync::{Arc, Mutex};

use futures_executor::block_on;
use zbus::connection;

use super::*;
use crate::daemon::FakeDaemon;
use crate::daemon::{Call, Failure};
use crate::rule::{Rule, Target};

/// polkit as a test sets it: yes or no for everyone, and the senders it was asked about.
#[derive(Clone)]
struct FakeAuthority {
    allow: bool,
    asked: Arc<Mutex<Vec<String>>>,
    /// What each rule change asked with, and whether it could prompt.
    prompts: Arc<Mutex<Vec<(Details, bool)>>>,
}

impl FakeAuthority {
    fn new(allow: bool) -> Self {
        Self {
            allow,
            asked: Arc::default(),
            prompts: Arc::default(),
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

    fn authorizes(
        &self,
        sender: &str,
        details: &Details,
        interactive: bool,
    ) -> impl Future<Output = Result<bool>> {
        self.asked.lock().unwrap().push(sender.to_owned());
        self.prompts
            .lock()
            .unwrap()
            .push((details.clone(), interactive));
        std::future::ready(Ok(self.allow))
    }
}

impl Reach for FakeDaemon {
    type Daemon = Self;

    fn daemon(&self) -> impl Future<Output = Result<Self>> {
        std::future::ready(Ok(self.clone()))
    }

    fn configured(&self) -> Configured {
        LOOSEST
    }
}

/// A configuration that holds nothing back, for the tests that are not about it.
const LOOSEST: Configured = Configured {
    implicit: DeviceTarget::Allow,
    inserted: InsertedDevicePolicy::Keep,
};

/// A daemon whose configuration file says `configured`.
struct Configure(FakeDaemon, Configured);

impl Reach for Configure {
    type Daemon = FakeDaemon;

    fn daemon(&self) -> impl Future<Output = Result<FakeDaemon>> {
        std::future::ready(Ok(self.0.clone()))
    }

    fn configured(&self) -> Configured {
        self.1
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

fn stick() -> crate::daemon::PluggedDevice {
    let mut stick = crate::daemon::PluggedDevice::new(0x2222, 0x0002, "Stick");
    stick.interfaces = vec![crate::rule::InterfaceType::Protocol(8, 6, 0x50)];
    stick
}

fn target_of(daemon: &FakeDaemon, handle: DeviceHandle) -> DeviceTarget {
    block_on(daemon.list_devices(&Rule::new(Target::Match)))
        .unwrap()
        .into_iter()
        .find(|d| d.handle == handle)
        .unwrap()
        .target
}

/// A daemon that let `stick` in while Paused, then went back to blocking unknown devices.
fn let_in() -> (FakeDaemon, DeviceHandle) {
    let daemon = FakeDaemon::new();
    block_on(daemon.set_parameter(implicit(DeviceTarget::Allow))).unwrap();
    let handle = daemon.plug(stick());
    block_on(daemon.set_parameter(implicit(DeviceTarget::Block))).unwrap();
    assert_eq!(target_of(&daemon, handle), DeviceTarget::Allow);
    (daemon, handle)
}

#[test]
fn a_device_the_policy_would_not_let_in_is_blocked_without_a_prompt() {
    let (daemon, handle) = let_in();
    let authority = FakeAuthority::new(true);
    assert_eq!(block_on(block(&daemon, &authority, ":1.7", handle)), Ok(()));
    assert_eq!(target_of(&daemon, handle), DeviceTarget::Block);
    assert_eq!(authority.asked(), vec![":1.7".to_owned()]);
    assert!(daemon.rule_file().is_empty(), "no rule is written");
}

#[test]
fn a_device_a_rule_allows_is_refused_before_polkit_is_asked() {
    let (daemon, handle) = let_in();
    block_on(daemon.apply_device_policy(handle, DeviceTarget::Allow, true)).unwrap();
    let authority = FakeAuthority::new(true);
    let refused = block_on(block(&daemon, &authority, ":1.7", handle));
    assert!(matches!(refused, Err(Error::Refused(_))), "{refused:?}");
    assert_eq!(target_of(&daemon, handle), DeviceTarget::Allow);
    assert_eq!(authority.asked(), Vec::<String>::new());
}

#[test]
fn nothing_is_blocked_while_paused_or_for_a_device_that_is_gone() {
    let (daemon, handle) = let_in();
    block_on(daemon.set_parameter(implicit(DeviceTarget::Allow))).unwrap();
    let authority = FakeAuthority::new(true);
    let paused = block_on(block(&daemon, &authority, ":1.7", handle));
    assert!(matches!(paused, Err(Error::Refused(_))), "{paused:?}");
    daemon.unplug(handle);
    let gone = block_on(block(&daemon, &authority, ":1.7", handle));
    assert!(matches!(gone, Err(Error::Refused(_))), "{gone:?}");
    assert_eq!(authority.asked(), Vec::<String>::new());
}

#[test]
fn a_caller_polkit_refuses_blocks_nothing() {
    let (daemon, handle) = let_in();
    let authority = FakeAuthority::new(false);
    assert_eq!(
        block_on(block(&daemon, &authority, ":1.7", handle)),
        Err(Error::NotAuthorized)
    );
    assert_eq!(target_of(&daemon, handle), DeviceTarget::Allow);
}

#[test]
fn the_app_blocks_a_device_through_the_bus() {
    let (daemon, handle) = let_in();
    let (conn, activity) = serve(&daemon, FakeAuthority::new(true));
    assert_eq!(block_on(block_device(&conn, handle)), Ok(()));
    assert_eq!(target_of(&daemon, handle), DeviceTarget::Block);
    assert_eq!(*activity.lock().unwrap(), vec![true, false]);
    let gone = block_on(block_device(&conn, DeviceHandle(9999)));
    assert!(matches!(gone, Err(Error::Refused(_))), "{gone:?}");
}

#[test]
fn a_value_looser_than_the_configured_one_is_refused_before_polkit_is_asked() {
    use DeviceTarget::{Block, Reject};
    let authority = FakeAuthority::new(true);
    let strict = Configure(
        FakeDaemon::new(),
        Configured {
            implicit: Reject,
            inserted: InsertedDevicePolicy::Reject,
        },
    );
    for change in [
        implicit(Block),
        inserted(InsertedDevicePolicy::Block),
        inserted(InsertedDevicePolicy::ApplyPolicy),
    ] {
        let result = block_on(protect(&strict, &authority, ":1.1", change));
        assert!(
            matches!(result, Err(Error::Refused(_))),
            "{change:?}: {result:?}"
        );
    }
    assert_eq!(authority.asked(), Vec::<String>::new());
    assert_eq!(
        value(&strict.0, ParameterName::ImplicitPolicyTarget),
        implicit(Block)
    );
}

#[test]
fn tightening_up_to_the_configured_value_still_goes_through() {
    use DeviceTarget::{Allow, Block, Reject};
    let daemon = FakeDaemon::new();
    block_on(daemon.set_parameter(implicit(Allow))).unwrap();
    let configured = Configure(
        daemon,
        Configured {
            implicit: Block,
            inserted: InsertedDevicePolicy::Block,
        },
    );
    let authority = FakeAuthority::new(true);
    for change in [
        implicit(Block),
        implicit(Reject),
        inserted(InsertedDevicePolicy::Block),
        inserted(InsertedDevicePolicy::Reject),
    ] {
        let result = block_on(protect(&configured, &authority, ":1.1", change));
        assert!(result.is_ok(), "{change:?}: {result:?}");
    }
}

#[test]
fn an_unreadable_configuration_refuses_every_loosening_but_not_the_strictest_value() {
    let authority = FakeAuthority::new(true);
    let unreadable = Configure(FakeDaemon::new(), Configured::STRICTEST);
    let looser = block_on(protect(
        &unreadable,
        &authority,
        ":1.1",
        inserted(InsertedDevicePolicy::ApplyPolicy),
    ));
    assert!(matches!(looser, Err(Error::Refused(_))), "{looser:?}");
    let tighter = block_on(protect(
        &unreadable,
        &authority,
        ":1.1",
        implicit(DeviceTarget::Reject),
    ));
    assert!(tighter.is_ok(), "{tighter:?}");
}

fn rules(texts: &[&str]) -> Vec<Rule> {
    texts
        .iter()
        .map(|t| crate::rule::parse_rule(t).unwrap())
        .collect()
}

#[test]
fn the_app_applies_a_rule_change_through_the_bus_with_one_interactive_prompt() {
    let daemon = FakeDaemon::new().with_rule_file(rules(&["allow id 1111:1111"]));
    let authority = FakeAuthority::new(true);
    let (conn, activity) = serve(&daemon, authority.clone());
    let target = rules(&["allow id 2222:2222", "block id 3333:3333"]);
    let outcome = block_on(apply_rules_through(
        &conn,
        "Office",
        &rules(&["allow id 1111:1111"]),
        &target,
        Options::default(),
    ))
    .unwrap();
    assert_eq!(
        (outcome.prompts, outcome.appended, outcome.removed),
        (1, 2, 1)
    );
    assert_eq!(daemon.rule_file(), target);
    let details = Details {
        label: "Office".to_owned(),
        added: 2,
        removed: 1,
        devices: 0,
    };
    assert_eq!(*authority.prompts.lock().unwrap(), vec![(details, true)]);
    assert_eq!(*activity.lock().unwrap(), vec![true, false]);
}

#[test]
fn the_bus_says_whether_a_failed_rule_change_wrote_anything() {
    let daemon = FakeDaemon::new().with_rule_file(rules(&["allow id 1111:1111"]));
    let expected = rules(&["allow id 1111:1111"]);
    let target = rules(&["allow id 2222:2222"]);
    let (denied, _) = serve(&daemon, FakeAuthority::new(false));
    let refused = block_on(apply_rules_through(
        &denied,
        "Office",
        &expected,
        &target,
        Options::default(),
    ));
    assert!(
        matches!(
            refused,
            Err(ApplyError::Daemon {
                cause: Error::NotAuthorized,
                left: Left::Unchanged,
                prompts: 1,
            })
        ),
        "{refused:?}"
    );
    let (conn, _) = serve(&daemon, FakeAuthority::new(true));
    let stale = block_on(apply_rules_through(
        &conn,
        "Office",
        &target,
        &expected,
        Options::default(),
    ));
    assert!(
        matches!(
            stale,
            Err(ApplyError::Daemon {
                cause: Error::Refused(_),
                left: Left::Unchanged,
                prompts: 0,
            })
        ),
        "{stale:?}"
    );
    // the append goes through, the remove does not: the change is unfinished
    daemon.fail_next(Call::RemoveRule, Failure::PolkitDenied);
    let half = block_on(apply_rules_through(
        &conn,
        "Office",
        &expected,
        &target,
        Options::default(),
    ));
    assert!(
        matches!(
            half,
            Err(ApplyError::Daemon {
                left: Left::Interrupted,
                ..
            })
        ),
        "{half:?}"
    );
    assert_eq!(
        daemon.rule_file(),
        rules(&["allow id 1111:1111", "allow id 2222:2222"])
    );
}

#[test]
fn a_label_is_cleaned_and_cut_before_polkit_shows_it() {
    let plan = block_on(crate::apply::plan(
        &FakeDaemon::new(),
        &rules(&["allow"]),
        Options::default(),
    ))
    .unwrap();
    let details = Details::of(&format!("a\nb{}", "x".repeat(500)), &plan);
    assert!(!details.label.contains('\n'));
    assert!(details.label.chars().count() <= LABEL_LIMIT);
    assert_eq!((details.added, details.removed, details.devices), (1, 0, 0));
}

#[test]
fn the_bus_names_the_rule_the_daemon_rejected_and_why() {
    let expected = rules(&["allow id 1111:1111"]);
    let daemon = FakeDaemon::new().with_rule_file(expected.clone());
    daemon.reject(rules(&["block id 3333:3333"])[0].clone(), "Invalid rule");
    let (conn, _) = serve(&daemon, FakeAuthority::new(true));
    // refused first: nothing was written
    let target = rules(&["block id 3333:3333", "allow id 2222:2222"]);
    let first = block_on(apply_rules_through(
        &conn,
        "Office",
        &expected,
        &target,
        Options::default(),
    ));
    assert_eq!(
        first,
        Err(ApplyError::Rejected {
            rule: target[0].clone(),
            reason: "Invalid rule".to_owned(),
            left: Left::Unchanged,
            prompts: 1,
        })
    );
    assert_eq!(daemon.rule_file(), expected);
    // refused after another rule went in: the change is unfinished
    let target = rules(&["allow id 2222:2222", "block id 3333:3333"]);
    let half = block_on(apply_rules_through(
        &conn,
        "Office",
        &expected,
        &target,
        Options::default(),
    ));
    assert_eq!(
        half,
        Err(ApplyError::Rejected {
            rule: target[1].clone(),
            reason: "Invalid rule".to_owned(),
            left: Left::Interrupted,
            prompts: 1,
        })
    );
}
