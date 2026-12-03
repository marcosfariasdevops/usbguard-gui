#![expect(clippy::string_slice, reason = "the test strings are ASCII")]

use std::future::Future;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use futures_executor::block_on;

use super::*;
use crate::daemon::{
    Call, Daemon, Events, Failure, FakeDaemon, ParameterName, PluggedDevice, Position, RuleId,
    RuleLine,
};
use crate::rule::{InterfaceType, parse_rule};

fn held(device: DeviceHandle, why: Why) -> Held {
    Held { device, why }
}

fn rule(text: &str) -> Rule {
    parse_rule(text).unwrap_or_else(|e| panic!("{text}: {e}"))
}

fn rules(texts: &[&str]) -> Vec<Rule> {
    texts.iter().map(|t| rule(t)).collect()
}

const KEYBOARD: &str = "allow id 046d:c31c";
const OLD: [&str; 3] = [KEYBOARD, "allow id dead:beef", "block id 0781:5567"];
const TARGET: [&str; 3] = [KEYBOARD, "allow id 046d:c077", "allow id 0781:5567"];

/// A directory that goes away with the test.
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        Self(std::env::temp_dir().join(format!(
            "usbguard-gui-apply-{}-{}",
            std::process::id(),
            COUNT.fetch_add(1, Ordering::Relaxed)
        )))
    }

    fn store(&self) -> Store {
        Store::at(&self.0)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A daemon with the old rules, a keyboard the old set allows, a mouse it does not know (blocked)
/// and a flash drive it blocks.
fn world() -> FakeDaemon {
    let fake = FakeDaemon::new().with_rule_file(rules(&OLD));
    let _ = fake.plug(PluggedDevice::new(0x046d, 0xc31c, "Keyboard"));
    let mut mouse = PluggedDevice::new(0x046d, 0xc077, "Mouse");
    mouse.interfaces = vec![InterfaceType::Protocol(3, 1, 2)];
    let _ = fake.plug(mouse);
    let mut flash = PluggedDevice::new(0x0781, 0x5567, "Flash");
    flash.interfaces = vec![InterfaceType::Protocol(8, 6, 80)];
    let _ = fake.plug(flash);
    fake
}

fn live(fake: &FakeDaemon) -> Vec<Rule> {
    block_on(fake.list_rules(None))
        .expect("the fake is running")
        .into_iter()
        .map(|r| r.rule)
        .collect()
}

/// Each device's state by vendor id, in plug order.
fn states(fake: &FakeDaemon) -> Vec<(u16, DeviceTarget)> {
    let mut devices = block_on(fake.list_devices(&Rule::new(Target::Match))).expect("running");
    devices.sort_by_key(|d| d.handle);
    devices
        .iter()
        .map(|d| {
            let product = d
                .rule
                .to_string()
                .split("id ")
                .nth(1)
                .and_then(|s| s.split(':').nth(1))
                .and_then(|s| u16::from_str_radix(&s[..4], 16).ok())
                .expect("a device rule has an id");
            (product, d.target)
        })
        .collect()
}

const ALLOW: DeviceTarget = DeviceTarget::Allow;
const BLOCK: DeviceTarget = DeviceTarget::Block;

/// A daemon that makes the n-th write fail and records the writes made.
struct Flaky {
    inner: FakeDaemon,
    fail_at: Option<(usize, Failure)>,
    log: Mutex<Vec<&'static str>>,
}

impl Flaky {
    fn new(inner: &FakeDaemon, fail_at: Option<(usize, Failure)>) -> Self {
        Self {
            inner: inner.clone(),
            fail_at,
            log: Mutex::new(Vec::new()),
        }
    }

    fn arm(&self, call: Call, name: &'static str) {
        let mut log = self.log.lock().expect("not poisoned");
        if let Some((at, failure)) = self.fail_at
            && at == log.len()
        {
            self.inner.fail_next(call, failure);
        }
        log.push(name);
    }

    fn writes(&self) -> Vec<&'static str> {
        self.log.lock().expect("not poisoned").clone()
    }
}

impl Daemon for Flaky {
    fn list_devices(&self, query: &Rule) -> impl Future<Output = Result<Vec<Device>>> + Send {
        self.inner.list_devices(query)
    }

    fn apply_device_policy(
        &self,
        device: DeviceHandle,
        target: DeviceTarget,
        permanent: bool,
    ) -> impl Future<Output = Result<Option<RuleId>>> + Send {
        self.arm(Call::ApplyDevicePolicy, "device");
        self.inner.apply_device_policy(device, target, permanent)
    }

    fn list_rules(
        &self,
        label: Option<&str>,
    ) -> impl Future<Output = Result<Vec<PolicyRule>>> + Send {
        self.inner.list_rules(label)
    }

    fn list_rule_lines(
        &self,
        label: Option<&str>,
    ) -> impl Future<Output = Result<Vec<RuleLine>>> + Send {
        self.inner.list_rule_lines(label)
    }

    fn append_rule(
        &self,
        rule: &Rule,
        position: Position,
        temporary: bool,
    ) -> impl Future<Output = Result<RuleId>> + Send {
        self.arm(Call::AppendRule, "append");
        self.inner.append_rule(rule, position, temporary)
    }

    fn remove_rule(&self, id: RuleId) -> impl Future<Output = Result<()>> + Send {
        self.arm(Call::RemoveRule, "remove");
        self.inner.remove_rule(id)
    }

    fn get_parameter(&self, name: ParameterName) -> impl Future<Output = Result<Parameter>> + Send {
        self.inner.get_parameter(name)
    }

    fn set_parameter(&self, value: Parameter) -> impl Future<Output = Result<Parameter>> + Send {
        self.inner.set_parameter(value)
    }

    fn events(&self) -> impl Future<Output = Result<Events>> + Send {
        self.inner.events()
    }
}

fn policy(id: u32, text: &str) -> PolicyRule {
    PolicyRule {
        id: RuleId(id),
        rule: rule(text),
    }
}

mod ordering {
    use super::*;

    fn steps_of(live: &[&str], to: &[&str]) -> (Vec<u32>, Vec<String>) {
        let live: Vec<PolicyRule> = live
            .iter()
            .enumerate()
            .map(|(i, t)| policy(u32::try_from(i).expect("small") + 1, t))
            .collect();
        let (remove, append) = steps(&live, &rules(to));
        (
            remove.iter().map(|r| r.id.0).collect(),
            append.iter().map(ToString::to_string).collect(),
        )
    }

    #[test]
    fn keeps_the_common_prefix_and_replaces_the_rest() {
        let (remove, append) = steps_of(
            &[
                "allow id 1111:1111",
                "allow id 2222:2222",
                "block id 3333:3333",
            ],
            &["allow id 1111:1111", "allow id 4444:4444"],
        );
        assert_eq!(remove, [2, 3]);
        assert_eq!(append, ["allow id 4444:4444"]);
    }

    #[test]
    fn reordering_is_remove_and_append() {
        let (remove, append) = steps_of(
            &["allow id 1111:1111", "allow id 2222:2222"],
            &["allow id 2222:2222", "allow id 1111:1111"],
        );
        assert_eq!(remove, [1]);
        assert_eq!(append, ["allow id 1111:1111"]);
    }

    #[test]
    fn an_empty_target_removes_everything() {
        let (remove, append) = steps_of(&["allow id 1111:1111", "allow id 2222:2222"], &[]);
        assert_eq!(remove, [1, 2]);
        assert_eq!(append, Vec::<String>::new());
    }

    #[test]
    fn equal_sets_need_nothing() {
        let (remove, append) = steps_of(&["allow id 1111:1111"], &["allow id 1111:1111"]);
        assert_eq!((remove, append), (Vec::new(), Vec::new()));
    }

    // #129: the daemon lists a rule's attributes in its own order and without the comment
    #[test]
    fn a_rule_the_daemon_lists_in_its_own_order_without_its_comment_is_kept() {
        let (remove, append) = steps_of(
            &[
                "block id 1111:1111",
                "allow id 046d:* with-interface 03:*:*",
            ],
            &[
                "block id 1111:1111 # first",
                "allow with-interface 03:*:* id 046d:*  # mice",
            ],
        );
        assert_eq!((remove, append), (Vec::new(), Vec::new()));
        // the order of the rules still counts, and so does the order of the values
        let (remove, append) = steps_of(
            &[
                "allow id 046d:* with-interface 03:*:*",
                "block id 1111:1111",
            ],
            &[
                "block id 1111:1111",
                "allow with-interface 03:*:* id 046d:* # mice",
            ],
        );
        assert_eq!(remove, [1]);
        assert_eq!(append, ["allow with-interface 03:*:* id 046d:* # mice"]);
        let (remove, append) = steps_of(
            &["allow with-interface equals-ordered { 03:01:01 03:01:02 }"],
            &["allow with-interface equals-ordered { 03:01:02 03:01:01 }"],
        );
        assert_eq!(remove, [1]);
        assert_eq!(append.len(), 1);
    }

    #[test]
    fn a_live_tail_that_starts_the_target_is_kept() {
        let (remove, append) = steps_of(
            &["allow id 9999:9999", "allow id 1111:1111"],
            &["allow id 1111:1111", "allow id 2222:2222"],
        );
        assert_eq!(remove, [1]);
        assert_eq!(append, ["allow id 2222:2222"]);
    }

    #[test]
    fn appends_come_before_removes_and_the_result_is_the_target() {
        let fake = world();
        let flaky = Flaky::new(&fake, None);
        let dir = TempDir::new();
        block_on(apply(
            &flaky,
            &dir.store(),
            &rules(&TARGET),
            Options::default(),
        ))
        .expect("applies");
        assert_eq!(
            flaky.writes(),
            ["append", "append", "remove", "remove", "device", "device"]
        );
        assert_eq!(live(&fake), rules(&TARGET));
        assert_eq!(fake.rule_file(), rules(&TARGET));
    }
}

mod happy_path {
    use super::*;

    #[test]
    fn the_plan_counts_the_prompts_before_anything_is_written() {
        let fake = world();
        let saves = fake.save_count();
        let plan = block_on(plan(&fake, &rules(&TARGET), Options::default())).expect("plans");
        assert_eq!(plan.append, rules(&TARGET[1..]));
        assert_eq!(plan.remove.len(), 2);
        assert_eq!(plan.devices.len(), 2);
        assert_eq!(plan.prompts(), 6);
        assert_eq!(fake.save_count(), saves, "a plan writes nothing");
        assert_eq!(live(&fake), rules(&OLD));
    }

    // #128: a change is computed from every live rule and every device, so one that cannot be read
    // stops it, by name, before anything is written
    #[test]
    fn a_live_rule_or_a_device_that_cannot_be_read_stops_the_change_by_name() {
        let with_device = world();
        let _ = with_device.plug_described("id 1234:5679 frobnicate 3");
        let cases = [
            (
                world().with_unparsed_rule("allow frobnicate 3"),
                "the rule `allow frobnicate 3`",
            ),
            (
                with_device,
                "the connected device `block id 1234:5679 frobnicate 3`",
            ),
        ];
        for (fake, named) in cases {
            let (saves, dir) = (fake.save_count(), TempDir::new());
            let flaky = Flaky::new(&fake, None);
            let result = block_on(apply(
                &flaky,
                &dir.store(),
                &rules(&TARGET),
                Options::default(),
            ));
            let Err(ApplyError::Daemon {
                cause: Error::Unreadable(why),
                left: Left::Unchanged,
                ..
            }) = &result
            else {
                panic!("{named}: {result:?}");
            };
            assert!(why.contains(named), "{why}");
            assert!(result.unwrap_err().to_string().contains(named));
            assert_eq!(flaky.writes(), [] as [&str; 0]);
            assert_eq!(fake.save_count(), saves);
            assert_eq!(dir.store().read(), Ok(None), "no journal is left");
        }
    }

    #[test]
    fn connected_devices_follow_the_new_policy_without_a_replug() {
        let fake = world();
        assert_eq!(
            states(&fake),
            [(0xc31c, ALLOW), (0xc077, BLOCK), (0x5567, BLOCK)]
        );
        let dir = TempDir::new();
        let outcome = block_on(apply(
            &fake,
            &dir.store(),
            &rules(&TARGET),
            Options::default(),
        ))
        .expect("applies");
        assert_eq!(
            outcome,
            Outcome {
                prompts: 6,
                appended: 2,
                removed: 2,
                devices_updated: 2,
                devices_gone: Vec::new(),
            }
        );
        assert_eq!(
            states(&fake),
            [(0xc31c, ALLOW), (0xc077, ALLOW), (0x5567, ALLOW)]
        );
        assert_eq!(dir.store().read(), Ok(None), "the journal is deleted");
    }

    // The daemon takes the first rule that applies and cannot apply `match`: at the next plug
    // the device is not authorized, so the plan must not authorize it now either.
    #[test]
    fn a_device_whose_first_applying_rule_is_match_is_not_authorized() {
        let fake = world();
        let target = rules(&["match id 046d:*", KEYBOARD, "allow id 046d:c077"]);
        let plan = block_on(plan(&fake, &target, Options::default())).expect("plans");
        assert_eq!(plan.devices, [], "neither the keyboard nor the mouse");
        assert_eq!(
            plan.undetermined,
            [
                held(DeviceHandle(1), Why::Unapplicable),
                held(DeviceHandle(2), Why::Unapplicable)
            ]
        );
        assert!(
            plan.lockout.is_some(),
            "the keyboard is lost at the next plug"
        );

        let dir = TempDir::new();
        let options = Options {
            allow_lockout: true,
            ..Options::default()
        };
        let outcome = block_on(apply(&fake, &dir.store(), &target, options)).expect("applies");
        assert_eq!(outcome.devices_updated, 0);
        assert_eq!(
            states(&fake),
            [(0xc31c, ALLOW), (0xc077, BLOCK), (0x5567, BLOCK)],
            "left as they were"
        );
        fake.restart();
        assert_eq!(
            states(&fake),
            [
                (0xc31c, DeviceTarget::Reject),
                (0xc077, DeviceTarget::Reject),
                (0x5567, BLOCK)
            ],
            "and the daemon rejects both when they appear again"
        );
    }

    // #127: the daemon compares the digits of an id as text, so the upper-case rule is another
    // rule, one that fits no device
    #[test]
    fn a_live_rule_with_an_upper_case_id_is_replaced_by_its_lower_case_form() {
        let fake = FakeDaemon::new().with_rule_file(rules(&["allow id 046D:C31C"]));
        let _ = fake.plug(PluggedDevice::new(0x046d, 0xc31c, "Keyboard"));
        assert_eq!(states(&fake), [(0xc31c, BLOCK)], "the rule fits no device");
        let target = rules(&[KEYBOARD]);
        let plan = block_on(plan(&fake, &target, Options::default())).expect("plans");
        assert_eq!(plan.append, target);
        assert_eq!(plan.remove.len(), 1);
        assert_eq!(plan.devices.len(), 1);
        let dir = TempDir::new();
        block_on(apply(&fake, &dir.store(), &target, Options::default())).expect("applies");
        assert_eq!(live(&fake), target);
        assert_eq!(states(&fake), [(0xc31c, ALLOW)]);
    }

    // #163: the old rules already allow a blocked device behind a hub the rules do not allow
    #[test]
    fn a_blocked_device_both_sets_allow_behind_a_blocked_hub_is_held_back() {
        let fake = FakeDaemon::new();
        let mut root = PluggedDevice::new(0x1d6b, 0x0002, "xHCI Host Controller");
        root.interfaces = vec![InterfaceType::Protocol(9, 0, 0)];
        root.hash = "hash-root-hub".to_owned();
        root.parent_hash = "hash-controller".to_owned();
        let _ = fake.plug(root);
        let mut hub = PluggedDevice::new(0x05e3, 0x0610, "Hub");
        hub.interfaces = vec![InterfaceType::Protocol(9, 0, 0)];
        let mut flash = PluggedDevice::new(0x0781, 0x5567, "Flash");
        flash.parent_hash.clone_from(&hub.hash);
        let _ = fake.plug(hub);
        let flash = fake.plug(flash);
        let allow = rule("allow id 0781:5567");
        block_on(fake.append_rule(&allow, Position::Last, false)).expect("appends");
        let plan = block_on(plan(&fake, &[allow], Options::default())).expect("plans");
        assert_eq!(plan.devices, []);
        assert_eq!(plan.undetermined, [held(flash, Why::BehindBlockedHub)]);
    }

    // #158: at the next boot the hub is blocked and the kernel never enumerates the keyboard
    #[test]
    fn a_device_behind_a_hub_the_rules_do_not_allow_is_not_authorized() {
        let fake = FakeDaemon::new();
        // the root hub the hub hangs from: without it the hub would be the root hub itself
        let mut root = PluggedDevice::new(0x1d6b, 0x0002, "xHCI Host Controller");
        root.interfaces = vec![InterfaceType::Protocol(9, 0, 0)];
        root.hash = "hash-root-hub".to_owned();
        root.parent_hash = "hash-controller".to_owned();
        let _ = fake.plug(root);
        let mut hub = PluggedDevice::new(0x05e3, 0x0610, "Hub");
        hub.interfaces = vec![InterfaceType::Protocol(9, 0, 0)];
        let mut keyboard = PluggedDevice::new(0x046d, 0xc31c, "Keyboard");
        keyboard.parent_hash.clone_from(&hub.hash);
        let hub = fake.plug(hub);
        let keyboard = fake.plug(keyboard);
        assert_eq!(
            states(&fake),
            [(0x0002, BLOCK), (0x0610, BLOCK), (0xc31c, BLOCK)]
        );

        let plan_for = |target: &[&str]| {
            block_on(plan(&fake, &rules(target), Options::default())).expect("plans")
        };
        let alone = plan_for(&[KEYBOARD]);
        assert_eq!(alone.devices, []);
        assert_eq!(alone.undetermined, [held(keyboard, Why::BehindBlockedHub)]);
        // a hub that a condition decides may be blocked too
        let unsure = plan_for(&["allow id 05e3:0610 if random", KEYBOARD]);
        assert_eq!(unsure.devices, []);
        assert_eq!(
            unsure.undetermined,
            [held(hub, Why::Condition), held(keyboard, Why::Condition)]
        );

        let target = ["allow id 05e3:0610", KEYBOARD];
        let both = plan_for(&target);
        let allow = |device| DeviceChange {
            device,
            target: ALLOW,
        };
        assert_eq!(both.devices, [allow(hub), allow(keyboard)]);
        assert_eq!(both.undetermined, []);
        let dir = TempDir::new();
        block_on(apply(
            &fake,
            &dir.store(),
            &rules(&target),
            Options::default(),
        ))
        .expect("applies");
        assert_eq!(
            states(&fake),
            [(0x0002, BLOCK), (0x0610, ALLOW), (0xc31c, ALLOW)]
        );
    }

    // #158: the daemon keeps the controllers that are there when it starts, whatever the rules say
    #[test]
    fn a_root_hub_without_a_rule_holds_nothing_back() {
        let fake = FakeDaemon::new();
        let keyboard = PluggedDevice::new(0x046d, 0xc31c, "Keyboard");
        let mut root = PluggedDevice::new(0x1d6b, 0x0002, "xHCI Host Controller");
        root.interfaces = vec![InterfaceType::Protocol(9, 0, 0)];
        root.hash.clone_from(&keyboard.parent_hash);
        root.parent_hash = "hash-controller".to_owned();
        let _ = fake.plug(root);
        let keyboard = fake.plug(keyboard);
        let plan = block_on(plan(&fake, &rules(&[KEYBOARD]), Options::default())).expect("plans");
        assert_eq!(
            plan.devices,
            [DeviceChange {
                device: keyboard,
                target: ALLOW
            }]
        );
        assert_eq!(plan.undetermined, []);
    }

    #[test]
    fn a_device_whose_outcome_does_not_change_is_left_alone() {
        let fake = world();
        let flaky = Flaky::new(&fake, None);
        let dir = TempDir::new();
        let target = rules(&[KEYBOARD, "allow id 046d:c077", "block id 0781:5567"]);
        block_on(apply(&flaky, &dir.store(), &target, Options::default())).expect("applies");
        assert_eq!(
            flaky.writes(),
            ["append", "append", "remove", "remove", "device"]
        );
        assert_eq!(
            states(&fake),
            [(0xc31c, ALLOW), (0xc077, ALLOW), (0x5567, BLOCK)]
        );
    }

    #[test]
    fn nothing_to_do_writes_nothing_and_leaves_no_journal() {
        let fake = world();
        let dir = TempDir::new();
        let outcome = block_on(apply(&fake, &dir.store(), &rules(&OLD), Options::default()))
            .expect("applies");
        assert_eq!(outcome, Outcome::default());
        assert_eq!(fake.save_count(), 0);
        assert_eq!(dir.store().read(), Ok(None));
    }

    #[test]
    fn a_blocked_device_is_blocked_now() {
        let fake = world();
        let dir = TempDir::new();
        // the flash drive stays blocked; the keyboard rule is replaced by a block, the mouse allowed
        let target = rules(&["block id 046d:c31c", "allow id 046d:c077"]);
        let options = Options {
            allow_lockout: true,
            ..Options::default()
        };
        block_on(apply(&fake, &dir.store(), &target, options)).expect("applies");
        assert_eq!(
            states(&fake),
            [(0xc31c, BLOCK), (0xc077, ALLOW), (0x5567, BLOCK)]
        );
    }
}

mod guard {
    use super::*;

    const LOCKING: [&str; 1] = ["block id 046d:c31c"];

    fn only_a_keyboard() -> FakeDaemon {
        let fake = FakeDaemon::new().with_rule_file(rules(&[KEYBOARD]));
        let _ = fake.plug(PluggedDevice::new(0x046d, 0xc31c, "Keyboard"));
        fake
    }

    #[test]
    fn a_change_that_leaves_no_input_device_is_refused_before_any_write() {
        let fake = only_a_keyboard();
        let dir = TempDir::new();
        let err = block_on(apply(
            &fake,
            &dir.store(),
            &rules(&LOCKING),
            Options::default(),
        ))
        .expect_err("refused");
        let ApplyError::Lockout(lockout) = err else {
            panic!("expected a lock-out, got {err:?}");
        };
        assert_eq!(lockout.devices.len(), 1);
        assert_eq!(fake.save_count(), 0);
        assert_eq!(live(&fake), rules(&[KEYBOARD]));
        assert_eq!(dir.store().read(), Ok(None));
    }

    #[test]
    fn the_dry_run_shows_the_lockout_and_the_override_goes_through() {
        let fake = only_a_keyboard();
        let dir = TempDir::new();
        let plan = block_on(plan(&fake, &rules(&LOCKING), Options::default())).expect("plans");
        assert!(plan.lockout_to_confirm().is_some());
        assert!(
            plan.lockout_now.is_some(),
            "blocking the keyboard now is seen too"
        );
        let options = Options {
            allow_lockout: true,
            ..Options::default()
        };
        block_on(apply(&fake, &dir.store(), &rules(&LOCKING), options)).expect("applies");
        assert_eq!(live(&fake), rules(&LOCKING));
    }

    #[test]
    fn another_input_device_makes_the_change_safe() {
        let fake = only_a_keyboard();
        let dir = TempDir::new();
        let options = Options {
            other_inputs: 1,
            ..Options::default()
        };
        block_on(apply(&fake, &dir.store(), &rules(&LOCKING), options)).expect("applies");
    }
}

mod journal {
    use super::*;

    #[test]
    fn a_journal_survives_a_round_trip_through_the_file() {
        let dir = TempDir::new();
        let journal = Journal {
            old: rules(&OLD),
            target: Vec::new(),
        };
        dir.store().write(&journal).expect("writes");
        assert_eq!(dir.store().read(), Ok(Some(journal)));
        dir.store().remove().expect("removes");
        dir.store().remove().expect("removing twice is fine");
        assert_eq!(dir.store().read(), Ok(None));
    }

    #[test]
    fn a_file_that_is_not_a_journal_is_an_error_not_an_empty_policy() {
        let dir = TempDir::new();
        std::fs::create_dir_all(&dir.0).expect("creates");
        for text in [
            "",
            "allow id 1:1\n",
            "# usbguard-gui rule change journal, version 1\n[old]\nallow id 1:1\n",
        ] {
            std::fs::write(dir.store().path(), text).expect("writes");
            assert!(dir.store().read().is_err(), "{text:?}");
        }
    }

    #[test]
    fn the_state_directory_follows_the_xdg_rules() {
        let at = |xdg: Option<&str>, home: Option<&str>| {
            let dirs = crate::store::Dirs::under(
                [None, xdg.map(Into::into), None],
                home.map(Into::into),
                "usbguard-gui",
            );
            Store::in_state_dir(&dirs).map(|s| s.path().to_owned())
        };
        let file = |dir: &str| PathBuf::from(dir).join("usbguard-gui").join(FILE_NAME);
        assert_eq!(at(Some("/s"), Some("/h")), Some(file("/s")));
        assert_eq!(at(None, Some("/h")), Some(file("/h/.local/state")));
        assert_eq!(at(Some("rel"), Some("/h")), Some(file("/h/.local/state")));
        assert_eq!(at(Some(""), Some("/h")), Some(file("/h/.local/state")));
        assert_eq!(
            at(
                Some("/h/.var/app/dev.marcosfarias.UsbguardGui.Kde/.local/state"),
                None
            ),
            Some(file(
                "/h/.var/app/dev.marcosfarias.UsbguardGui.Kde/.local/state"
            ))
        );
        assert_eq!(at(None, None), None);
    }

    #[test]
    fn a_journal_that_cannot_be_written_stops_the_change_before_any_write() {
        let fake = world();
        let dir = TempDir::new();
        std::fs::create_dir_all(&dir.0).expect("creates");
        let blocker = dir.0.join("file");
        std::fs::write(&blocker, "").expect("writes");
        let store = Store::at(blocker.join("below a file"));
        let err =
            block_on(apply(&fake, &store, &rules(&TARGET), Options::default())).expect_err("fails");
        assert!(matches!(err, ApplyError::Journal(_)), "{err:?}");
        assert_eq!(fake.save_count(), 0);
    }

    #[test]
    fn a_leftover_journal_blocks_a_new_change_until_it_is_settled() {
        let fake = world();
        let dir = TempDir::new();
        let flaky = Flaky::new(&fake, Some((2, Failure::PolkitDenied)));
        let _ = block_on(apply(
            &flaky,
            &dir.store(),
            &rules(&TARGET),
            Options::default(),
        ));
        let err = block_on(apply(&fake, &dir.store(), &rules(&OLD), Options::default()))
            .expect_err("refused");
        assert_eq!(err, ApplyError::Pending);
    }
}

mod interruptions {
    use super::*;

    const FAILURES: [Failure; 2] = [Failure::PolkitDenied, Failure::DaemonVanished];

    fn only_old_or_target(fake: &FakeDaemon, expected: &[&str]) {
        assert_eq!(live(fake), rules(expected), "the live policy");
        assert_eq!(fake.rule_file(), rules(expected), "the rule file");
    }

    /// Every write in turn fails, then the leftover is settled either way.
    #[test]
    #[expect(
        clippy::excessive_nesting,
        reason = "one scenario matrix over writes, failures and resolutions"
    )]
    fn whichever_write_fails_the_policy_ends_as_exactly_old_or_new() {
        let writes = 6;
        for failure in FAILURES {
            for at in 0..writes {
                for resolution in [Resolution::RestoreOld, Resolution::FinishTarget] {
                    let ctx = format!("{failure:?} at write {at}, {resolution:?}");
                    let fake = world();
                    let dir = TempDir::new();
                    let store = dir.store();
                    let flaky = Flaky::new(&fake, Some((at, failure)));

                    let err = block_on(apply(&flaky, &store, &rules(&TARGET), Options::default()))
                        .expect_err(&ctx);
                    let ApplyError::Daemon {
                        cause,
                        left,
                        prompts,
                    } = err
                    else {
                        panic!("{ctx}: {err:?}");
                    };
                    assert_eq!(prompts, at + 1, "{ctx}: the failed write counts");
                    match failure {
                        Failure::PolkitDenied => assert_eq!(cause, Error::NotAuthorized, "{ctx}"),
                        Failure::DaemonVanished => assert_eq!(cause, Error::NotRunning, "{ctx}"),
                        Failure::Fails => unreachable!("{ctx}: not a failure this test makes"),
                    }
                    // the daemon comes back (a restart reads the rule file) before the next start
                    fake.start();

                    let found = block_on(pending(&fake, &store)).expect(&ctx);
                    let Some(found) = found else {
                        assert_eq!(left, Left::Unchanged, "{ctx}");
                        assert_eq!(at, 0, "{ctx}: only a first write that was refused");
                        only_old_or_target(&fake, &OLD);
                        continue;
                    };
                    assert_eq!(left, Left::Interrupted, "{ctx}");

                    block_on(resolve(
                        &fake,
                        &store,
                        &found.journal,
                        resolution,
                        Options::default(),
                    ))
                    .expect(&ctx);
                    let (expected, middle, last) = match resolution {
                        Resolution::RestoreOld => (OLD, BLOCK, BLOCK),
                        Resolution::FinishTarget => (TARGET, ALLOW, ALLOW),
                    };
                    only_old_or_target(&fake, &expected);
                    assert_eq!(
                        states(&fake),
                        [(0xc31c, ALLOW), (0xc077, middle), (0x5567, last)],
                        "{ctx}: the devices follow"
                    );
                    assert_eq!(store.read(), Ok(None), "{ctx}: the journal is gone");
                }
            }
        }
    }

    #[test]
    fn a_refused_first_write_leaves_the_policy_untouched_and_no_journal() {
        let fake = world();
        let dir = TempDir::new();
        let flaky = Flaky::new(&fake, Some((0, Failure::PolkitDenied)));
        let err = block_on(apply(
            &flaky,
            &dir.store(),
            &rules(&TARGET),
            Options::default(),
        ))
        .expect_err("denied");
        assert_eq!(
            err,
            ApplyError::Daemon {
                cause: Error::NotAuthorized,
                left: Left::Unchanged,
                prompts: 1
            }
        );
        assert_eq!(dir.store().read(), Ok(None));
        only_old_or_target(&fake, &OLD);
    }

    // #129: the daemon lists the target's rules in its own attribute order, without comments
    #[test]
    fn a_leftover_whose_target_is_live_in_the_daemons_form_is_the_target() {
        let dir = TempDir::new();
        let journal = Journal {
            old: rules(&["allow id dead:beef"]),
            target: rules(&[
                "allow id 046d:c31c # keyboard",
                "allow name \"x\" id dead:beef",
                "block id 0781:5567",
            ]),
        };
        dir.store().write(&journal).expect("writes");
        let live_is = |texts: &[&str]| {
            let fake = FakeDaemon::new().with_rule_file(rules(texts));
            block_on(pending(&fake, &dir.store()))
                .expect("reads")
                .expect("a journal")
                .live
        };
        assert_eq!(
            live_is(&[
                "allow id 046d:c31c",
                "allow id dead:beef name \"x\"",
                "block id 0781:5567"
            ]),
            Live::Target
        );
        assert_eq!(live_is(&["allow id dead:beef # as it was"]), Live::Old);
        assert_eq!(live_is(&["allow id 046d:c31c"]), Live::Mixed);
    }

    #[test]
    fn the_leftover_says_what_is_live() {
        // after one append the policy is old then new: mixed
        let fake = world();
        let dir = TempDir::new();
        let flaky = Flaky::new(&fake, Some((1, Failure::PolkitDenied)));
        let _ = block_on(apply(
            &flaky,
            &dir.store(),
            &rules(&TARGET),
            Options::default(),
        ));
        let found = block_on(pending(&fake, &dir.store()))
            .expect("reads")
            .expect("a journal");
        assert_eq!(found.live, Live::Mixed);
        assert_eq!(found.journal.old, rules(&OLD));
        assert_eq!(found.journal.target, rules(&TARGET));

        // after the rules, before the devices: the target
        let fake = world();
        let dir = TempDir::new();
        let flaky = Flaky::new(&fake, Some((4, Failure::PolkitDenied)));
        let _ = block_on(apply(
            &flaky,
            &dir.store(),
            &rules(&TARGET),
            Options::default(),
        ));
        let found = block_on(pending(&fake, &dir.store())).expect("reads");
        assert_eq!(found.map(|p| p.live), Some(Live::Target));
    }

    #[test]
    fn a_leftover_that_is_already_the_old_set_resolves_without_a_write() {
        let fake = world();
        let dir = TempDir::new();
        let flaky = Flaky::new(&fake, Some((0, Failure::DaemonVanished)));
        let _ = block_on(apply(
            &flaky,
            &dir.store(),
            &rules(&TARGET),
            Options::default(),
        ));
        fake.start();
        let found = block_on(pending(&fake, &dir.store()))
            .expect("reads")
            .expect("kept");
        assert_eq!(found.live, Live::Old);
        let saves = fake.save_count();
        let outcome = block_on(resolve(
            &fake,
            &dir.store(),
            &found.journal,
            Resolution::RestoreOld,
            Options::default(),
        ))
        .expect("resolves");
        assert_eq!(outcome, Outcome::default());
        assert_eq!(fake.save_count(), saves);
        assert_eq!(dir.store().read(), Ok(None));
    }

    // #158: putting the old rules back does not authorize what they do not reach either
    #[test]
    fn restoring_the_old_set_leaves_a_device_behind_a_hub_it_does_not_allow() {
        let fake = FakeDaemon::new();
        let mut root = PluggedDevice::new(0x1d6b, 0x0002, "xHCI Host Controller");
        root.interfaces = vec![InterfaceType::Protocol(9, 0, 0)];
        root.hash = "hash-root-hub".to_owned();
        root.parent_hash = "hash-controller".to_owned();
        let _ = fake.plug(root);
        let mut hub = PluggedDevice::new(0x05e3, 0x0610, "Hub");
        hub.interfaces = vec![InterfaceType::Protocol(9, 0, 0)];
        let mut keyboard = PluggedDevice::new(0x046d, 0xc31c, "Keyboard");
        keyboard.parent_hash.clone_from(&hub.hash);
        let _ = fake.plug(hub);
        let keyboard = fake.plug(keyboard);
        let restore = |old: &[&str], target: &[&str]| {
            let journal = Journal {
                old: rules(old),
                target: rules(target),
            };
            block_on(plan_resolution(
                &fake,
                &journal,
                Resolution::RestoreOld,
                Options::default(),
            ))
            .expect("plans")
        };
        let held = restore(&[KEYBOARD], &["block id 046d:c31c"]);
        assert_eq!(held.devices, []);
        assert_eq!(
            held.undetermined,
            [super::held(keyboard, Why::BehindBlockedHub)]
        );
        let hub_rule = "block id 05e3:0610";
        let reached = restore(
            &["allow id 05e3:0610", KEYBOARD],
            &["allow id 05e3:0610", "block id 046d:c31c"],
        );
        assert_eq!(
            reached.devices,
            [DeviceChange {
                device: keyboard,
                target: ALLOW
            }]
        );
        // a hub the old set blocks holds the keyboard back as one it does not name
        let blocked = restore(&[hub_rule, KEYBOARD], &[hub_rule, "block id 046d:c31c"]);
        assert_eq!(blocked.devices, []);
        assert_eq!(
            blocked.undetermined,
            [super::held(keyboard, Why::BehindBlockedHub)]
        );
    }

    #[test]
    fn a_daemon_that_is_down_cannot_be_compared_yet() {
        let fake = world();
        let dir = TempDir::new();
        let flaky = Flaky::new(&fake, Some((2, Failure::DaemonVanished)));
        let _ = block_on(apply(
            &flaky,
            &dir.store(),
            &rules(&TARGET),
            Options::default(),
        ));
        let err = block_on(pending(&fake, &dir.store())).expect_err("down");
        assert!(matches!(
            err,
            ApplyError::Daemon {
                cause: Error::NotRunning,
                ..
            }
        ));
        assert!(dir.store().read().expect("reads").is_some());
    }

    #[test]
    fn a_device_unplugged_before_its_turn_is_reported_not_fatal() {
        let fake = world();
        let dir = TempDir::new();
        let plan = block_on(plan(&fake, &rules(&TARGET), Options::default())).expect("plans");
        let gone = plan.devices[0].device;
        let store = dir.store();
        let journal = Journal {
            old: rules(&OLD),
            target: rules(&TARGET),
        };
        store.write(&journal).expect("writes");
        fake.unplug(gone);
        let mut stale = plan;
        stale.append.clear();
        stale.remove.clear();
        let mut outcome = Outcome::default();
        block_on(write_all(&fake, &stale, &mut outcome)).expect("runs");
        assert_eq!(outcome.devices_gone, [gone]);
        assert_eq!(outcome.devices_updated, 1);
    }
}

/// One prompt through the helper (ADR 0015): the helper's checks, run in process against the fake
/// daemon, and the app's journal around them.
mod one_prompt {
    use super::*;
    use crate::protect::{Authority, Details, apply_rules_on};

    /// polkit as a test sets it: yes or no to every prompt, and what each prompt named.
    #[derive(Default)]
    struct Polkit {
        deny: bool,
        asked: Mutex<Vec<(Details, bool)>>,
    }

    impl Polkit {
        fn denying() -> Self {
            Self {
                deny: true,
                ..Self::default()
            }
        }

        fn asked(&self) -> Vec<(Details, bool)> {
            self.asked.lock().expect("not poisoned").clone()
        }
    }

    impl Authority for Polkit {
        fn allows(&self, _sender: &str) -> impl Future<Output = Result<bool>> + Send {
            std::future::ready(Ok(false))
        }

        fn may(
            &self,
            _sender: &str,
            _action: &'static str,
        ) -> impl Future<Output = Result<bool>> + Send {
            std::future::ready(Ok(true))
        }

        fn authorizes(
            &self,
            _sender: &str,
            details: &Details,
            interactive: bool,
        ) -> impl Future<Output = Result<bool>> + Send {
            self.asked
                .lock()
                .expect("not poisoned")
                .push((details.clone(), interactive));
            std::future::ready(Ok(!self.deny))
        }
    }

    /// The helper in process: it reaches `daemon` and asks `polkit`, as the service does.
    struct InProcess<'a, D> {
        daemon: &'a D,
        polkit: Polkit,
    }

    impl<'a, D> InProcess<'a, D> {
        fn new(daemon: &'a D) -> Self {
            Self {
                daemon,
                polkit: Polkit::default(),
            }
        }
    }

    impl<D: Daemon + Sync> Helper for InProcess<'_, D> {
        fn apply_rules(
            &self,
            label: &str,
            expected: &[Rule],
            target: &[Rule],
            options: Options,
        ) -> impl Future<Output = std::result::Result<Outcome, ApplyError>> {
            let request = Request {
                expected: expected.to_vec(),
                target: target.to_vec(),
                options,
            };
            async move { apply_rules_on(self.daemon, &self.polkit, ":1.5", true, label, &request).await }
        }

        fn apply_preset(
            &self,
            id: &str,
            expected: &[Rule],
            target: &[Rule],
            options: Options,
        ) -> impl Future<Output = std::result::Result<Outcome, ApplyError>> {
            self.apply_rules(id, expected, target, options)
        }
    }

    fn request(expected: &[&str], target: &[&str]) -> Request {
        Request {
            expected: rules(expected),
            target: rules(target),
            options: Options::default(),
        }
    }

    fn refused_unchanged(result: &std::result::Result<Outcome, ApplyError>) -> bool {
        matches!(
            result,
            Err(ApplyError::Daemon {
                cause: Error::Refused(_),
                left: Left::Unchanged,
                ..
            })
        )
    }

    #[test]
    fn a_whole_change_is_one_prompt_that_names_it_and_counts_it() {
        let fake = world();
        let helper = InProcess::new(&fake);
        let dir = TempDir::new();
        let options = Options {
            through_helper: true,
            ..Options::default()
        };
        let plan = block_on(plan(&fake, &rules(&TARGET), options)).expect("plans");
        assert_eq!((plan.writes(), plan.prompts()), (6, 1));
        let outcome = block_on(apply_through(
            &fake,
            &helper,
            &dir.store(),
            "Office",
            &rules(&TARGET),
            options,
        ))
        .expect("applies");
        assert_eq!(
            (outcome.prompts, outcome.appended, outcome.removed),
            (1, 2, 2)
        );
        assert_eq!(outcome.devices_updated, 2);
        assert_eq!(live(&fake), rules(&TARGET));
        assert_eq!(
            states(&fake),
            [(0xc31c, ALLOW), (0xc077, ALLOW), (0x5567, ALLOW)]
        );
        let details = Details {
            action: crate::protect::APPLY_ACTION,
            pairs: vec![
                ("added", "2".to_owned()),
                ("allowing", "2".to_owned()),
                ("removed", "2".to_owned()),
                ("devices", "2".to_owned()),
            ],
        };
        assert_eq!(helper.polkit.asked(), [(details, true)]);
        assert_eq!(dir.store().read(), Ok(None));
    }

    #[test]
    fn rule_text_that_does_not_parse_or_is_too_large_is_refused() {
        let good = ["allow id 046d:c31c"];
        let bad = Request::parse(
            &good,
            &["allow id 046d:c31c", "allow id"],
            Options::default(),
        );
        assert!(matches!(bad, Err(Error::Refused(_))), "{bad:?}");
        let comment = Request::parse(&good, &["# only a comment"], Options::default());
        assert!(matches!(comment, Err(Error::Refused(_))), "{comment:?}");
        let many = vec!["allow"; crate::rule::SET_MAX_RULES + 1];
        let large = Request::parse(&good, &many, Options::default());
        assert!(matches!(large, Err(Error::Refused(_))), "{large:?}");
        let fine = Request::parse(&good, &["allow  id 046D:C31C"], Options::default());
        assert_eq!(
            fine.map(|r| r.target.iter().map(ToString::to_string).collect()),
            Ok(vec!["allow id 046D:C31C".to_owned()]),
            "the helper writes the rule as its own printer prints it, the id as written"
        );
    }

    #[test]
    fn nothing_is_applied_while_paused_and_polkit_is_not_asked() {
        let fake = world();
        block_on(fake.set_parameter(Parameter::ImplicitPolicyTarget(DeviceTarget::Allow)))
            .expect("sets");
        let polkit = Polkit::default();
        let result = block_on(apply_rules_on(
            &fake,
            &polkit,
            ":1.5",
            true,
            "Office",
            &request(&OLD, &TARGET),
        ));
        assert!(refused_unchanged(&result), "{result:?}");
        assert_eq!(polkit.asked(), Vec::new());
        assert_eq!(live(&fake), rules(&OLD));
    }

    #[test]
    fn live_rules_other_than_the_expected_ones_are_refused_before_polkit() {
        let fake = world();
        let polkit = Polkit::default();
        let result = block_on(apply_rules_on(
            &fake,
            &polkit,
            ":1.5",
            true,
            "Office",
            &request(&[KEYBOARD], &TARGET),
        ));
        assert!(refused_unchanged(&result), "{result:?}");
        assert_eq!(polkit.asked(), Vec::new());
        assert_eq!(fake.save_count(), 0);
    }

    #[test]
    fn a_lockout_is_refused_before_polkit_unless_allowed() {
        let fake = FakeDaemon::new().with_rule_file(rules(&[KEYBOARD]));
        let _ = fake.plug(PluggedDevice::new(0x046d, 0xc31c, "Keyboard"));
        let polkit = Polkit::default();
        let mut locking = request(&[KEYBOARD], &["block id 046d:c31c"]);
        let result = block_on(apply_rules_on(
            &fake, &polkit, ":1.5", true, "Lock", &locking,
        ));
        assert!(matches!(result, Err(ApplyError::Lockout(_))), "{result:?}");
        assert_eq!(polkit.asked(), Vec::new());
        locking.options.allow_lockout = true;
        block_on(apply_rules_on(
            &fake, &polkit, ":1.5", true, "Lock", &locking,
        ))
        .expect("applies once the user allowed it");
        assert_eq!(live(&fake), rules(&["block id 046d:c31c"]));
    }

    #[test]
    fn a_dismissed_prompt_writes_nothing_and_drops_the_journal() {
        let fake = world();
        let helper = InProcess {
            daemon: &fake,
            polkit: Polkit::denying(),
        };
        let dir = TempDir::new();
        let result = block_on(apply_through(
            &fake,
            &helper,
            &dir.store(),
            "Office",
            &rules(&TARGET),
            Options::default(),
        ));
        assert!(
            matches!(
                result,
                Err(ApplyError::Daemon {
                    cause: Error::NotAuthorized,
                    left: Left::Unchanged,
                    ..
                })
            ),
            "{result:?}"
        );
        assert_eq!(helper.polkit.asked().len(), 1);
        assert_eq!(fake.save_count(), 0);
        assert_eq!(dir.store().read(), Ok(None));
    }

    /// polkit that lets the rules change while its prompt is open.
    /// What changes while the prompt is open.
    #[derive(Clone, Copy)]
    enum Meddle {
        AppendRule,
        Pause,
        PlugMouse,
    }

    /// polkit that lets something change while its prompt is open, then says yes.
    struct Meddling<'a>(&'a FakeDaemon, Meddle);

    impl Authority for Meddling<'_> {
        fn allows(&self, _sender: &str) -> impl Future<Output = Result<bool>> + Send {
            std::future::ready(Ok(false))
        }

        fn may(
            &self,
            _sender: &str,
            _action: &'static str,
        ) -> impl Future<Output = Result<bool>> + Send {
            std::future::ready(Ok(true))
        }

        fn authorizes(
            &self,
            _sender: &str,
            _details: &Details,
            _interactive: bool,
        ) -> impl Future<Output = Result<bool>> + Send {
            let (fake, meddle) = (self.0.clone(), self.1);
            async move {
                match meddle {
                    Meddle::AppendRule => {
                        let meddled = rule("allow id 1234:5678");
                        fake.append_rule(&meddled, Position::Last, false)
                            .await
                            .expect("appends");
                    }
                    Meddle::Pause => {
                        fake.set_parameter(Parameter::ImplicitPolicyTarget(DeviceTarget::Allow))
                            .await
                            .expect("pauses");
                    }
                    Meddle::PlugMouse => {
                        // blocked now, allowed by the target: one more device update
                        let mut mouse = PluggedDevice::new(0x046d, 0xc077, "Second Mouse");
                        mouse.interfaces = vec![InterfaceType::Protocol(3, 1, 2)];
                        let _ = fake.plug(mouse);
                    }
                }
                Ok(true)
            }
        }
    }

    #[test]
    fn rules_that_change_while_the_prompt_is_open_are_refused() {
        let fake = world();
        let result = block_on(apply_rules_on(
            &fake,
            &Meddling(&fake, Meddle::AppendRule),
            ":1.5",
            true,
            "Office",
            &request(&OLD, &TARGET),
        ));
        assert!(refused_unchanged(&result), "{result:?}");
        assert_eq!(
            fake.rule_file().len(),
            OLD.len() + 1,
            "only the meddling write"
        );
    }

    #[test]
    fn pausing_while_the_prompt_is_open_writes_nothing() {
        let fake = world();
        let result = block_on(apply_rules_on(
            &fake,
            &Meddling(&fake, Meddle::Pause),
            ":1.5",
            true,
            "Office",
            &request(&OLD, &TARGET),
        ));
        assert!(refused_unchanged(&result), "{result:?}");
        assert_eq!(live(&fake), rules(&OLD));
        assert_eq!(fake.save_count(), 0);
    }

    #[test]
    fn a_device_plugged_in_while_the_prompt_is_open_writes_nothing() {
        let fake = world();
        let before = states(&fake);
        let result = block_on(apply_rules_on(
            &fake,
            &Meddling(&fake, Meddle::PlugMouse),
            ":1.5",
            true,
            "Office",
            &request(&OLD, &TARGET),
        ));
        assert!(refused_unchanged(&result), "{result:?}");
        assert_eq!(live(&fake), rules(&OLD));
        assert_eq!(fake.save_count(), 0);
        assert_eq!(states(&fake)[..before.len()], before[..]);
    }

    #[test]
    fn a_change_with_nothing_to_write_asks_nobody() {
        let fake = world();
        let polkit = Polkit::default();
        let outcome = block_on(apply_rules_on(
            &fake,
            &polkit,
            ":1.5",
            true,
            "Same",
            &request(&OLD, &OLD),
        ))
        .expect("nothing to do");
        assert_eq!(outcome, Outcome::default());
        assert_eq!(polkit.asked(), Vec::new());
    }

    #[test]
    fn a_failure_half_way_keeps_the_journal_and_one_more_call_resolves_it() {
        let fake = world();
        // the two appends go through, the first remove fails
        let flaky = Flaky::new(&fake, Some((2, Failure::PolkitDenied)));
        let helper = InProcess::new(&flaky);
        let dir = TempDir::new();
        let result = block_on(apply_through(
            &flaky,
            &helper,
            &dir.store(),
            "Office",
            &rules(&TARGET),
            Options::default(),
        ));
        assert!(
            matches!(
                result,
                Err(ApplyError::Daemon {
                    left: Left::Interrupted,
                    ..
                })
            ),
            "{result:?}"
        );
        let found = block_on(pending(&fake, &dir.store()))
            .expect("reads")
            .expect("a journal");
        assert_eq!(found.live, Live::Mixed);

        let helper = InProcess::new(&fake);
        let outcome = block_on(resolve_through(
            &fake,
            &helper,
            &dir.store(),
            &found.journal,
            Resolution::FinishTarget,
            ("Office", None),
            Options::default(),
        ))
        .expect("resolves");
        assert_eq!(outcome.prompts, 1);
        assert_eq!(helper.polkit.asked().len(), 1);
        assert_eq!(live(&fake), rules(&TARGET));
        assert_eq!(dir.store().read(), Ok(None));
    }

    #[test]
    fn restoring_through_the_helper_puts_the_old_rules_back() {
        let fake = world();
        let flaky = Flaky::new(&fake, Some((2, Failure::PolkitDenied)));
        let dir = TempDir::new();
        let _ = block_on(apply_through(
            &flaky,
            &InProcess::new(&flaky),
            &dir.store(),
            "Office",
            &rules(&TARGET),
            Options::default(),
        ));
        let journal = dir.store().read().expect("reads").expect("kept");
        block_on(resolve_through(
            &fake,
            &InProcess::new(&fake),
            &dir.store(),
            &journal,
            Resolution::RestoreOld,
            ("Office", None),
            Options::default(),
        ))
        .expect("resolves");
        assert_eq!(live(&fake), rules(&OLD));
        assert_eq!(dir.store().read(), Ok(None));
    }

    #[test]
    fn a_refused_resolution_keeps_the_journal() {
        let fake = world();
        let dir = TempDir::new();
        let journal = Journal {
            old: rules(&OLD),
            target: rules(&TARGET),
        };
        dir.store().write(&journal).expect("writes");
        let helper = InProcess {
            daemon: &fake,
            polkit: Polkit::denying(),
        };
        let result = block_on(resolve_through(
            &fake,
            &helper,
            &dir.store(),
            &journal,
            Resolution::FinishTarget,
            ("Office", None),
            Options::default(),
        ));
        assert!(
            matches!(
                result,
                Err(ApplyError::Daemon {
                    left: Left::Interrupted,
                    ..
                })
            ),
            "{result:?}"
        );
        assert_eq!(dir.store().read(), Ok(Some(journal)));
    }
}
