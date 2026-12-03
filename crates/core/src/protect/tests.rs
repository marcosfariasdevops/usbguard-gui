#![expect(clippy::string_slice, reason = "the test strings are ASCII")]

use std::os::unix::net::UnixStream;
use std::sync::{Arc, Mutex};

use futures_executor::block_on;
use zbus::connection;

use super::*;
use crate::daemon::FakeDaemon;
use crate::daemon::{Call, Events, Failure, PolicyRule, Position, RuleId, RuleLine};
use crate::rule::{Rule, Target};

/// Something done while a password prompt is open.
type Meddle = Arc<Mutex<Option<Box<dyn FnMut() + Send>>>>;

/// polkit as a test sets it: yes or no for everyone, and the senders it was asked about.
#[derive(Clone)]
struct FakeAuthority {
    allow: bool,
    /// Whether the caller is one polkit would never allow: no prompt is offered either.
    never: bool,
    asked: Arc<Mutex<Vec<String>>>,
    /// What each check with details asked with, and whether it could prompt.
    prompts: Arc<Mutex<Vec<(Details, bool)>>>,
    /// Runs once, at the first prompt, before it is answered.
    meddle: Meddle,
}

impl FakeAuthority {
    fn new(allow: bool) -> Self {
        Self {
            allow,
            never: false,
            asked: Arc::default(),
            prompts: Arc::default(),
            meddle: Arc::default(),
        }
    }

    /// polkit that says yes, after `meddle` ran while the first prompt was open.
    fn meddling(meddle: impl FnMut() + Send + 'static) -> Self {
        let authority = Self::new(true);
        *authority.meddle.lock().unwrap() = Some(Box::new(meddle));
        authority
    }

    fn prompts(&self) -> Vec<(Details, bool)> {
        self.prompts.lock().unwrap().clone()
    }

    /// polkit for an inactive or remote session, or a system user: no to both actions, no prompt.
    fn refusing() -> Self {
        Self {
            never: true,
            ..Self::new(false)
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

    fn may(&self, sender: &str, _action: &'static str) -> impl Future<Output = Result<bool>> {
        self.asked.lock().unwrap().push(sender.to_owned());
        std::future::ready(Ok(!self.never))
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
        if interactive && let Some(mut meddle) = self.meddle.lock().unwrap().take() {
            meddle();
        }
        std::future::ready(Ok(self.allow && !self.never))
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

/// A daemon that counts how often the helper reached for it.
struct Watched(FakeDaemon, Arc<Mutex<usize>>);

impl Watched {
    fn new(daemon: FakeDaemon) -> Self {
        Self(daemon, Arc::default())
    }

    fn reached(&self) -> usize {
        *self.1.lock().unwrap()
    }
}

impl Reach for Watched {
    type Daemon = FakeDaemon;

    fn daemon(&self) -> impl Future<Output = Result<FakeDaemon>> {
        *self.1.lock().unwrap() += 1;
        std::future::ready(Ok(self.0.clone()))
    }

    fn configured(&self) -> Configured {
        LOOSEST
    }
}

/// A daemon that counts every call made to it, reads and writes.
struct Counted(FakeDaemon, Arc<Mutex<usize>>);

impl Counted {
    fn new(daemon: FakeDaemon) -> Self {
        Self(daemon, Arc::default())
    }

    fn calls(&self) -> usize {
        *self.1.lock().unwrap()
    }

    fn count(&self) -> &FakeDaemon {
        *self.1.lock().unwrap() += 1;
        &self.0
    }
}

impl Daemon for Counted {
    fn list_devices(&self, query: &Rule) -> impl Future<Output = Result<Vec<Device>>> + Send {
        self.count().list_devices(query)
    }

    fn apply_device_policy(
        &self,
        device: DeviceHandle,
        target: DeviceTarget,
        permanent: bool,
    ) -> impl Future<Output = Result<Option<RuleId>>> + Send {
        self.count().apply_device_policy(device, target, permanent)
    }

    fn list_rules(
        &self,
        label: Option<&str>,
    ) -> impl Future<Output = Result<Vec<PolicyRule>>> + Send {
        self.count().list_rules(label)
    }

    fn list_rule_lines(
        &self,
        label: Option<&str>,
    ) -> impl Future<Output = Result<Vec<RuleLine>>> + Send {
        self.count().list_rule_lines(label)
    }

    fn append_rule(
        &self,
        rule: &Rule,
        position: Position,
        temporary: bool,
    ) -> impl Future<Output = Result<RuleId>> + Send {
        self.count().append_rule(rule, position, temporary)
    }

    fn remove_rule(&self, id: RuleId) -> impl Future<Output = Result<()>> + Send {
        self.count().remove_rule(id)
    }

    fn get_parameter(&self, name: ParameterName) -> impl Future<Output = Result<Parameter>> + Send {
        self.count().get_parameter(name)
    }

    fn set_parameter(&self, value: Parameter) -> impl Future<Output = Result<Parameter>> + Send {
        self.count().set_parameter(value)
    }

    fn events(&self) -> impl Future<Output = Result<Events>> + Send {
        self.count().events()
    }
}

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
fn loosening_is_refused_and_changes_nothing() {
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
fn a_device_a_rule_allows_is_refused() {
    let (daemon, handle) = let_in();
    block_on(daemon.apply_device_policy(handle, DeviceTarget::Allow, true)).unwrap();
    let authority = FakeAuthority::new(true);
    let refused = block_on(block(&daemon, &authority, ":1.7", handle));
    assert!(matches!(refused, Err(Error::Refused(_))), "{refused:?}");
    assert_eq!(target_of(&daemon, handle), DeviceTarget::Allow);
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
fn a_value_looser_than_the_configured_one_is_refused() {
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
        action: APPLY_ACTION,
        pairs: vec![
            ("added", "2".to_owned()),
            ("allowing", "1".to_owned()),
            ("removed", "1".to_owned()),
            ("devices", "0".to_owned()),
        ],
    };
    assert_eq!(authority.prompts(), vec![(details, true)]);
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
fn the_caller_s_label_is_never_shown_and_a_name_is_cleaned_and_cut() {
    let plan = block_on(crate::apply::plan(
        &FakeDaemon::new(),
        &rules(&["allow", "block id 1111:1111"]),
        Options::default(),
    ))
    .unwrap();
    let rules_only = Details::of_change(APPLY_ACTION, None, &plan);
    assert_eq!(rules_only.get("label"), None);
    assert_eq!(rules_only.get("name"), None);
    assert_eq!(
        (
            rules_only.get("added"),
            rules_only.get("allowing"),
            rules_only.get("removed"),
            rules_only.get("devices")
        ),
        (Some("2"), Some("1"), Some("0"), Some("0"))
    );
    let named = Details::of_change(
        APPLY_PRESET_ACTION,
        Some(&format!("a\nb{}", "x".repeat(500))),
        &plan,
    );
    let name = named.get("name").unwrap();
    assert!(!name.contains('\n'));
    assert!(name.chars().count() <= LABEL_LIMIT);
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

/// The states a refused caller could tell apart before ADR 0019: Paused on or off, Locked, the
/// daemon gone.
fn daemons_in_every_state() -> Vec<FakeDaemon> {
    let paused = FakeDaemon::new();
    block_on(paused.set_parameter(implicit(DeviceTarget::Allow))).unwrap();
    let locked = FakeDaemon::new();
    block_on(locked.set_parameter(inserted(InsertedDevicePolicy::Block))).unwrap();
    let gone = FakeDaemon::new();
    gone.stop();
    vec![FakeDaemon::new(), paused, locked, gone]
}

#[test]
fn a_caller_polkit_would_never_allow_learns_nothing_from_set_parameter() {
    for daemon in daemons_in_every_state() {
        let reach = Watched::new(daemon);
        let authority = FakeAuthority::refusing();
        for change in [
            inserted(InsertedDevicePolicy::ApplyPolicy),
            inserted(InsertedDevicePolicy::Block),
            inserted(InsertedDevicePolicy::Keep),
            implicit(DeviceTarget::Block),
            implicit(DeviceTarget::Allow),
        ] {
            assert_eq!(
                block_on(protect(&reach, &authority, ":1.9", change)),
                Err(Error::NotAuthorized),
                "{change:?}"
            );
        }
        assert_eq!(reach.reached(), 0, "the daemon was not asked anything");
    }
}

#[test]
fn a_caller_polkit_would_never_allow_learns_nothing_from_block_device() {
    let (daemon, let_in) = let_in();
    let blocked = daemon.plug(stick());
    assert_eq!(target_of(&daemon, blocked), DeviceTarget::Block);
    let by_rule = daemon.plug(stick());
    block_on(daemon.apply_device_policy(by_rule, DeviceTarget::Allow, true)).unwrap();
    let reach = Watched::new(daemon.clone());
    let authority = FakeAuthority::refusing();
    for device in [let_in, blocked, by_rule, DeviceHandle(9999)] {
        assert_eq!(
            block_on(block(&reach, &authority, ":1.9", device)),
            Err(Error::NotAuthorized),
            "{device}"
        );
    }
    daemon.stop();
    assert_eq!(
        block_on(block(&reach, &authority, ":1.9", let_in)),
        Err(Error::NotAuthorized)
    );
    assert_eq!(reach.reached(), 0, "the daemon was not asked anything");
}

#[test]
fn a_caller_polkit_would_never_allow_learns_nothing_from_apply_rules() {
    let live = rules(&["allow id 1111:1111"]);
    let other = rules(&["allow id 2222:2222"]);
    let daemon = FakeDaemon::new().with_rule_file(live.clone());
    let reach = Watched::new(daemon.clone());
    let counted = Counted::new(daemon.clone());
    let authority = FakeAuthority::refusing();
    let not_authorized = Err(ApplyError::Daemon {
        cause: Error::NotAuthorized,
        left: Left::Unchanged,
        prompts: 0,
    });
    // a right guess of the live rules, a wrong one, and a change with nothing to write
    for (expected, target) in [(&live, &other), (&other, &live), (&live, &live)] {
        let request = apply::Request {
            expected: expected.clone(),
            target: target.clone(),
            options: Options::default(),
        };
        for interactive in [true, false] {
            let result = block_on(apply_rules(
                &reach,
                &authority,
                ":1.9",
                interactive,
                "Office",
                &request,
            ));
            assert_eq!(result, not_authorized);
            let on = block_on(apply_rules_on(
                &counted,
                &authority,
                ":1.9",
                interactive,
                "Office",
                &request,
            ));
            assert_eq!(on, not_authorized);
        }
    }
    assert_eq!(reach.reached(), 0, "the daemon was not reached");
    assert_eq!(counted.calls(), 0, "the daemon was not asked anything");
    assert!(authority.prompts.lock().unwrap().is_empty(), "no prompt");
    assert_eq!(daemon.rule_file(), live);
}

#[test]
fn a_refused_rule_change_costs_a_caller_polkit_could_allow_no_prompt() {
    let daemon = FakeDaemon::new().with_rule_file(rules(&["allow id 1111:1111"]));
    let authority = FakeAuthority::new(true);
    let stale = apply::Request {
        expected: rules(&["allow id 2222:2222"]),
        target: rules(&["allow id 3333:3333"]),
        options: Options::default(),
    };
    let result = block_on(apply_rules(
        &daemon, &authority, ":1.5", true, "Office", &stale,
    ));
    assert!(
        matches!(
            result,
            Err(ApplyError::Daemon {
                cause: Error::Refused(_),
                left: Left::Unchanged,
                ..
            })
        ),
        "{result:?}"
    );
    assert!(authority.prompts.lock().unwrap().is_empty(), "no prompt");
}

#[test]
fn the_bus_tells_a_refused_caller_only_that_it_is_refused() {
    let (daemon, let_in) = let_in();
    let blocked = daemon.plug(stick());
    block_on(daemon.set_parameter(implicit(DeviceTarget::Allow))).unwrap();
    let (conn, _) = serve(&daemon, FakeAuthority::refusing());
    assert_eq!(
        block_on(set(&conn, inserted(InsertedDevicePolicy::ApplyPolicy))),
        Err(Error::NotAuthorized)
    );
    for device in [let_in, blocked, DeviceHandle(9999)] {
        assert_eq!(
            block_on(block_device(&conn, device)),
            Err(Error::NotAuthorized),
            "{device}"
        );
    }
    let stale = block_on(apply_rules_through(
        &conn,
        "Office",
        &rules(&["allow id 2222:2222"]),
        &rules(&["allow id 3333:3333"]),
        Options::default(),
    ));
    assert!(
        matches!(
            stale,
            Err(ApplyError::Daemon {
                cause: Error::NotAuthorized,
                left: Left::Unchanged,
                ..
            })
        ),
        "{stale:?}"
    );
}

#[test]
fn a_device_is_blockable_only_when_the_rules_are_certain_not_to_let_it_in() {
    let keyboard = Device {
        handle: DeviceHandle(1),
        target: DeviceTarget::Allow,
        rule: "allow id 046d:c31c with-interface 03:01:01"
            .parse()
            .unwrap(),
        unreadable: None,
    };
    let block = DeviceTarget::Block;
    let rules =
        |texts: &[&str]| -> Vec<Rule> { texts.iter().map(|t| t.parse().unwrap()).collect() };
    assert!(blockable(&keyboard, &[], block));
    assert!(!blockable(
        &keyboard,
        &rules(&["allow id 046d:c31c"]),
        block
    ));
    assert!(!blockable(
        &keyboard,
        &rules(&["allow id 046d:c31c if random"]),
        block
    ));
    // The daemon takes the first rule that applies and rejects the device over `match` and
    // `device`: the allow rule after it lets nothing in.
    for first in ["match id 046d:*", "device id 046d:c31c"] {
        assert!(
            blockable(&keyboard, &rules(&[first, "allow id 046d:c31c"]), block),
            "{first}"
        );
    }
    assert!(!blockable(
        &keyboard,
        &rules(&["match id 1234:*", "allow id 046d:c31c"]),
        block
    ));
    // Paused: nothing is blockable.
    assert!(!blockable(&keyboard, &[], DeviceTarget::Allow));
}

/// The polkit file the packages install has each action the helper asks about, with the defaults
/// ADR 0007, 0015 and 0020 give them, and messages that name only what the helper passes.
#[test]
fn the_packaged_polkit_actions_are_the_ones_the_helper_asks_about() {
    let policy = include_str!("../../../../packaging/helper/dev.marcosfarias.UsbguardGui.policy");
    let action = |id: &str| {
        let start = policy
            .find(&format!("<action id=\"{id}\">"))
            .unwrap_or_else(|| panic!("{id} is missing"));
        let end = start + policy[start..].find("</action>").unwrap();
        &policy[start..end]
    };
    for (id, active) in [
        (ACTION, "yes"),
        (READ_PRESETS_ACTION, "yes"),
        (APPLY_ACTION, "auth_admin"),
        (SAVE_PRESET_ACTION, "auth_admin"),
        (SAVE_NEW_PRESET_ACTION, "auth_admin"),
        (RENAME_PRESET_ACTION, "auth_admin"),
        (DELETE_PRESET_ACTION, "auth_admin"),
        (APPLY_PRESET_ACTION, "auth_admin"),
        (READ_STATE_ACTION, "yes"),
        (PAUSE_ACTION, "auth_admin"),
    ] {
        let text = action(id);
        assert!(
            text.contains(&format!("<allow_active>{active}</allow_active>")),
            "{id}"
        );
        assert!(text.contains("<allow_inactive>no</allow_inactive>"), "{id}");
        assert!(text.contains("<allow_any>no</allow_any>"), "{id}");
    }
    assert!(!policy.contains(">auth_admin_keep<"));
    assert!(
        !policy.contains("$(label)"),
        "the caller's label is never shown"
    );
    assert!(action(APPLY_ACTION).contains("not a saved preset"));
    assert!(action(SAVE_NEW_PRESET_ACTION).contains("the new USB preset “$(name)”"));
    assert!(action(SAVE_PRESET_ACTION).contains("$(removed) removed; $(moved) moved)"));
    for id in [
        SAVE_PRESET_ACTION,
        SAVE_NEW_PRESET_ACTION,
        DELETE_PRESET_ACTION,
        APPLY_PRESET_ACTION,
    ] {
        assert!(action(id).contains("“$(name)”"), "{id}");
    }
    assert!(action(RENAME_PRESET_ACTION).contains("“$(was)” to “$(name)”"));
    assert!(action(PAUSE_ACTION).contains("for $(minutes) minutes"));
}

#[path = "presets_tests.rs"]
mod presets;

#[path = "policy_tests.rs"]
mod policy;

#[path = "keep_tests.rs"]
mod held;
