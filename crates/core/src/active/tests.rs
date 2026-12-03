use std::future::Future;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use futures_executor::block_on;

use super::*;
use crate::apply::{ApplyError, Options, Outcome, Request, Resolution};
use crate::daemon::{
    Call, DeviceHandle, Events, Failure as Fault, FakeDaemon, InsertedDevicePolicy, PluggedDevice,
    PolicyRule, Position, Result as DaemonResult, RuleId,
};
use crate::protect::{Authority, Details, apply_rules_on};
use crate::rule::{InterfaceType, parse_rule};

/// A directory that goes away with the test.
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "usbguard-gui-active-{}-{}",
            std::process::id(),
            COUNT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        Self(dir)
    }

    fn presets(&self) -> Presets {
        Presets::open(Some(self.0.join("presets")))
    }

    fn state(&self) -> File<State> {
        File::open(Some(self.0.join("state.toml")))
    }

    /// A tracker with a Helper that keeps the active preset, which has none yet.
    fn tracker(&self) -> Tracker {
        let mut tracker = Tracker::new(self.state());
        tracker.set_active(None, true);
        tracker
    }

    fn journal(&self) -> Store {
        Store::at(self.0.join("journal"))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn rule(text: &str) -> Rule {
    parse_rule(text).unwrap_or_else(|e| panic!("{text}: {e}"))
}

fn rules(texts: &[&str]) -> Vec<Rule> {
    texts.iter().map(|t| rule(t)).collect()
}

fn strings(texts: &[&str]) -> Vec<String> {
    texts.iter().map(|t| (*t).to_owned()).collect()
}

fn lines(texts: &[&str]) -> Vec<RuleLine> {
    texts
        .iter()
        .zip(1..)
        .map(|(text, id)| RuleLine {
            id: RuleId(id),
            text: (*text).to_owned(),
            rule: parse_rule(text),
        })
        .collect()
}

const KEYBOARD: &str = "allow id 046d:c31c";
const OLD: [&str; 3] = [KEYBOARD, "allow id dead:beef", "block id 0781:5567"];
const NEW: [&str; 3] = [KEYBOARD, "allow id 046d:c077", "allow id 0781:5567"];

/// A daemon with the old rules, a keyboard both sets allow, a mouse only the new one allows and a
/// flash drive the old set blocks and the new one allows.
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

fn live(fake: &FakeDaemon) -> Vec<String> {
    block_on(fake.list_rules(None))
        .expect("running")
        .iter()
        .map(|r| r.rule.to_string())
        .collect()
}

fn live_lines(fake: &FakeDaemon) -> Vec<RuleLine> {
    block_on(fake.list_rule_lines(None)).expect("running")
}

fn targets(fake: &FakeDaemon) -> Vec<DeviceTarget> {
    let mut devices = block_on(fake.list_devices(&Rule::new(Target::Match))).expect("running");
    devices.sort_by_key(|d| d.handle);
    devices.iter().map(|d| d.target).collect()
}

/// The presets "Old" and "New", and the id of "New".
fn library(dir: &TempDir) -> (Presets, String) {
    let mut presets = dir.presets();
    presets
        .create("Old", &format!("# the old set\n\n{}\n", OLD.join("\n")))
        .unwrap();
    let id = presets.create("New", &NEW.join("\n")).unwrap();
    (presets, id)
}

/// No helper: the per-write path.
type NoHelper = InProcess<'static, FakeDaemon>;

fn apply_plain(fake: &FakeDaemon, dir: &TempDir, preset: &Preset) -> Result<Outcome, Failure> {
    block_on(apply(
        fake,
        &dir.journal(),
        0,
        (None::<&NoHelper>, Via::Rules("New")),
        preset,
        false,
    ))
}

mod equality {
    use super::*;

    #[test]
    fn comments_and_blank_lines_do_not_count_and_the_form_is_canonical() {
        let dir = TempDir::new();
        let mut presets = dir.presets();
        let id = presets
            .create(
                "Home",
                "# home\n\nallow  id 1234:5678\n   \nblock id dead:beef\n",
            )
            .unwrap();
        let preset = presets.get(&id).unwrap();
        assert_eq!(preset.unparsed_count(), 0);
        assert!(equals(
            preset,
            &lines(&["allow id 1234:5678", "block id dead:beef"])
        ));
    }

    // #127: the daemon compares the digits of an id as text
    #[test]
    fn an_id_in_upper_case_is_another_rule() {
        let dir = TempDir::new();
        let mut presets = dir.presets();
        let id = presets.create("Home", "allow id 046d:c31c\n").unwrap();
        let preset = presets.get(&id).unwrap();
        assert!(equals(preset, &lines(&["allow id 046d:c31c"])));
        assert!(!equals(preset, &lines(&["allow id 046D:C31C"])));
    }

    // #129: the daemon lists a rule's attributes in its own order and without its comment
    #[test]
    fn a_rules_attribute_order_and_its_comment_do_not_count() {
        let dir = TempDir::new();
        let mut presets = dir.presets();
        let id = presets
            .create("Mice", "allow with-interface 03:*:* id 046d:*  # mice\n")
            .unwrap();
        let preset = presets.get(&id).unwrap();
        assert!(equals(
            preset,
            &lines(&["allow id 046d:* with-interface 03:*:*"])
        ));
        assert!(
            preset
                .text()
                .contains("allow with-interface 03:*:* id 046d:* # mice"),
            "the preset keeps its text: {}",
            preset.text()
        );
        // what the rule says still counts
        assert!(!equals(
            preset,
            &lines(&["allow id 046d:* with-interface 03:01:*"])
        ));
        let id = presets
            .create(
                "Ordered",
                "allow with-interface equals-ordered { 03:01:01 03:01:02 }\n",
            )
            .unwrap();
        assert!(!equals(
            presets.get(&id).unwrap(),
            &lines(&["allow with-interface equals-ordered { 03:01:02 03:01:01 }"])
        ));
    }

    #[test]
    fn applying_a_preset_the_daemon_holds_in_its_own_form_writes_nothing() {
        let fake = FakeDaemon::new().with_rule_file(rules(&[
            "allow id 046d:* with-interface 03:*:*",
            "block id 0781:5567",
        ]));
        let _ = fake.plug(PluggedDevice::new(0x046d, 0xc31c, "Keyboard"));
        let dir = TempDir::new();
        let mut presets = dir.presets();
        let id = presets
            .create(
                "Mice",
                "# input\nallow with-interface 03:*:* id 046d:*  # mice\nblock id 0781:5567 # sticks\n",
            )
            .unwrap();
        let preset = presets.get(&id).unwrap();
        let target = applicable(preset).unwrap();
        let plan = block_on(apply::plan(&fake, &target, Options::default())).unwrap();
        assert!(plan.is_empty(), "{plan:?}");
        let review = block_on(review(&fake, preset, 0, false)).unwrap();
        assert!(review.diff.is_empty(), "{:?}", review.diff);
        assert_eq!(review.prompts, 0);
        let saves = fake.save_count();
        assert_eq!(apply_plain(&fake, &dir, preset), Ok(Outcome::default()));
        assert_eq!(fake.save_count(), saves);
    }

    #[test]
    fn a_preset_with_comments_and_its_own_attribute_order_is_active_after_apply() {
        let fake = world();
        let dir = TempDir::new();
        let mut presets = dir.presets();
        let id = presets
            .create(
                "Mice",
                "allow with-interface 03:*:* id 046d:*  # mice\nallow id 0781:5567 # stick\n",
            )
            .unwrap();
        let preset = presets.get(&id).unwrap();
        let mut tracker = dir.tracker();
        let done = apply_plain(&fake, &dir, preset);
        assert!(done.is_ok(), "{done:?}");
        tracker.applied(&id, &done).unwrap();
        assert_eq!(
            live(&fake),
            strings(&[
                "allow id 046d:* with-interface 03:*:*",
                "allow id 0781:5567"
            ]),
            "the daemon lists in its order, without comments"
        );
        tracker.listed(Some(live_lines(&fake)), &mut presets.clone());
        assert_eq!(tracker.status(&presets), Status::Active);
        assert!(tracker.diff(preset).unwrap().is_empty());
        // and a second Apply has nothing to write
        assert_eq!(apply_plain(&fake, &dir, preset), Ok(Outcome::default()));
    }

    #[test]
    fn order_counts() {
        let dir = TempDir::new();
        let mut presets = dir.presets();
        let id = presets
            .create("Home", "allow id 1234:5678\nblock id dead:beef\n")
            .unwrap();
        let preset = presets.get(&id).unwrap();
        assert!(equals(
            preset,
            &lines(&["allow id 1234:5678", "block id dead:beef"])
        ));
        assert!(!equals(
            preset,
            &lines(&["block id dead:beef", "allow id 1234:5678"])
        ));
        assert!(!equals(preset, &lines(&["allow id 1234:5678"])));
    }

    #[test]
    fn a_preset_with_a_line_that_does_not_parse_never_equals_and_cannot_be_applied() {
        let dir = TempDir::new();
        let mut presets = dir.presets();
        let id = presets
            .create("Odd", "allow id 1234:5678\nallow frobnicate yes\n")
            .unwrap();
        let preset = presets.get(&id).unwrap();
        assert_eq!(preset.unparsed_count(), 1);
        assert!(!equals(preset, &lines(&["allow id 1234:5678"])));
        assert_eq!(applicable(preset), Err(Failure::Unparsed(1)));
        let fake = world();
        assert_eq!(apply_plain(&fake, &dir, preset), Err(Failure::Unparsed(1)));
        assert_eq!(live(&fake), strings(&OLD));
    }
}

mod differences {
    use super::*;

    #[test]
    fn added_removed_and_moved_rules_are_told_apart() {
        let found = diff(
            &strings(&[
                "allow id 0001:0001",
                "allow id 0002:0002",
                "block id 0003:0003",
                "allow id 0004:0004",
            ]),
            &strings(&[
                "allow id 0002:0002",
                "allow id 0004:0004",
                "allow id 0001:0001",
                "allow id 0005:0005",
            ]),
        );
        assert_eq!(found.added, strings(&["allow id 0005:0005"]));
        assert_eq!(found.removed, strings(&["block id 0003:0003"]));
        assert_eq!(found.moved, strings(&["allow id 0001:0001"]));
    }

    #[test]
    fn equal_sets_have_no_diff_and_copies_pair_one_by_one() {
        assert!(diff(&strings(&OLD), &strings(&OLD)).is_empty());
        let found = diff(
            &strings(&["allow id 0001:0001", "allow id 0001:0001"]),
            &strings(&["allow id 0001:0001"]),
        );
        assert_eq!(found.removed, strings(&["allow id 0001:0001"]));
        assert!(found.added.is_empty() && found.moved.is_empty());
    }

    #[test]
    fn every_rule_not_in_the_preset_is_a_removal_wherever_it_came_from() {
        // the daemon lists rules.d's rules with rules.conf's: a complete preset removes them
        let fake = world();
        block_on(fake.append_rule(&rule("allow id aaaa:bbbb"), Position::Last, false)).unwrap();
        let dir = TempDir::new();
        let (presets, id) = library(&dir);
        let review = block_on(review(&fake, presets.get(&id).unwrap(), 0, true)).unwrap();
        assert_eq!(
            review.diff.removed,
            strings(&[
                "allow id dead:beef",
                "block id 0781:5567",
                "allow id aaaa:bbbb"
            ])
        );
        assert_eq!(
            review.diff.added,
            strings(&["allow id 046d:c077", "allow id 0781:5567"])
        );
        assert_eq!(review.prompts, 1);
    }

    // #163: a device behind a hub the preset does not allow stays blocked; the review names it
    #[test]
    fn the_review_names_a_device_held_back_behind_a_blocked_hub() {
        let fake = FakeDaemon::new();
        let mut root = PluggedDevice::new(0x1d6b, 0x0002, "xHCI Host Controller");
        root.interfaces = vec![InterfaceType::Protocol(9, 0, 0)];
        root.hash = "hash-root-hub".to_owned();
        root.parent_hash = "hash-controller".to_owned();
        let _ = fake.plug(root);
        let mut hub = PluggedDevice::new(0x05e3, 0x0610, "Hub");
        hub.interfaces = vec![InterfaceType::Protocol(9, 0, 0)];
        let mut flash = PluggedDevice::new(0x0781, 0x5567, "Flash");
        flash.interfaces = vec![InterfaceType::Protocol(8, 6, 80)];
        flash.parent_hash.clone_from(&hub.hash);
        let _ = fake.plug(hub);
        let _ = fake.plug(flash);
        let dir = TempDir::new();
        let mut presets = dir.presets();
        let id = presets.create("Flash only", "allow id 0781:5567").unwrap();
        let first = block_on(review(&fake, presets.get(&id).unwrap(), 0, false)).unwrap();
        assert_eq!(first.held_back.hub, ["Flash"]);

        let id = presets
            .create("Hub and flash", "allow id 05e3:0610\nallow id 0781:5567")
            .unwrap();
        let second = block_on(review(&fake, presets.get(&id).unwrap(), 0, false)).unwrap();
        assert_eq!(second.held_back, HeldBack::default());
    }

    #[test]
    fn the_review_names_the_broad_rules_the_apply_adds() {
        let fake = world();
        let dir = TempDir::new();
        let mut presets = dir.presets();
        let id = presets
            .create(
                "Wide",
                "allow id 046d:c31c\nallow with-interface 03:*:* # mice\nallow id aaaa:bbbb if true\nblock\n",
            )
            .unwrap();
        let review = block_on(review(&fake, presets.get(&id).unwrap(), 0, true)).unwrap();
        assert_eq!(
            review.broad,
            [
                BroadRule {
                    rule: "allow with-interface 03:*:*".to_owned(),
                    kinds: vec![crate::rule::Broad::InterfaceOnly],
                    live: false,
                },
                BroadRule {
                    rule: "allow id aaaa:bbbb if true".to_owned(),
                    kinds: vec![crate::rule::Broad::Condition],
                    live: false,
                },
            ]
        );
    }

    #[test]
    fn a_broad_rule_that_is_already_live_is_listed_and_marked() {
        let fake = FakeDaemon::new().with_rule_file(rules(&["allow with-interface 03:*:*"]));
        let dir = TempDir::new();
        let mut presets = dir.presets();
        let id = presets
            .create("Same", "allow with-interface 03:*:*\nallow id 1111:2222\n")
            .unwrap();
        let review = block_on(review(&fake, presets.get(&id).unwrap(), 0, true)).unwrap();
        assert_eq!(
            review.broad,
            [BroadRule {
                rule: "allow with-interface 03:*:*".to_owned(),
                kinds: vec![crate::rule::Broad::InterfaceOnly],
                live: true,
            }]
        );
    }

    #[test]
    fn without_the_helper_the_review_counts_every_write() {
        let fake = world();
        let dir = TempDir::new();
        let (presets, id) = library(&dir);
        let review = block_on(review(&fake, presets.get(&id).unwrap(), 0, false)).unwrap();
        // two appends, two removes, the mouse and the flash drive allowed now
        assert_eq!(review.prompts, 6);
        assert_eq!(review.lockout, None);
    }
}

mod protection_states {
    use super::*;

    fn set(fake: &FakeDaemon, value: Parameter) {
        block_on(fake.set_parameter(value)).unwrap();
    }

    #[test]
    fn applying_is_refused_while_paused_with_nothing_written() {
        let fake = world();
        set(&fake, Parameter::ImplicitPolicyTarget(DeviceTarget::Allow));
        let dir = TempDir::new();
        let (presets, id) = library(&dir);
        let preset = presets.get(&id).unwrap();
        let saves = fake.save_count();
        assert_eq!(
            block_on(review(&fake, preset, 0, true)),
            Err(Failure::Paused)
        );
        assert_eq!(apply_plain(&fake, &dir, preset), Err(Failure::Paused));
        let helper = InProcess::new(&fake);
        assert_eq!(
            block_on(apply(
                &fake,
                &dir.journal(),
                0,
                (Some(&helper), Via::Rules("New")),
                preset,
                false
            )),
            Err(Failure::Paused)
        );
        assert_eq!(helper.polkit.asked(), 0);
        assert_eq!(live(&fake), strings(&OLD));
        assert_eq!(fake.save_count(), saves);
        assert_eq!(dir.journal().read(), Ok(None));
        let mut tracker = dir.tracker();
        tracker
            .applied(&id, &apply_plain(&fake, &dir, preset))
            .unwrap();
        assert_eq!(tracker.active(), None);
    }

    #[test]
    fn applying_works_while_protected() {
        let fake = world();
        let dir = TempDir::new();
        let (presets, id) = library(&dir);
        assert!(apply_plain(&fake, &dir, presets.get(&id).unwrap()).is_ok());
        assert_eq!(live(&fake), strings(&NEW));
    }

    #[test]
    fn applying_works_while_locked() {
        let fake = world();
        set(
            &fake,
            Parameter::InsertedDevicePolicy(InsertedDevicePolicy::Block),
        );
        let dir = TempDir::new();
        let (presets, id) = library(&dir);
        let helper = InProcess::new(&fake);
        let result = block_on(apply(
            &fake,
            &dir.journal(),
            0,
            (Some(&helper), Via::Rules("New")),
            presets.get(&id).unwrap(),
            false,
        ));
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(live(&fake), strings(&NEW));
        assert_eq!(helper.polkit.asked(), 1);
    }
}

mod applying {
    use super::*;

    #[test]
    fn connected_devices_follow_the_new_preset_without_a_replug() {
        let fake = world();
        assert_eq!(
            targets(&fake),
            [
                DeviceTarget::Allow,
                DeviceTarget::Block,
                DeviceTarget::Block
            ]
        );
        let dir = TempDir::new();
        let (presets, id) = library(&dir);
        let helper = InProcess::new(&fake);
        block_on(apply(
            &fake,
            &dir.journal(),
            0,
            (Some(&helper), Via::Rules("New")),
            presets.get(&id).unwrap(),
            false,
        ))
        .unwrap();
        assert_eq!(targets(&fake), [DeviceTarget::Allow; 3]);
        assert_eq!(fake.rule_file(), rules(&NEW));
    }

    #[test]
    fn the_active_preset_changes_only_once_an_apply_has_succeeded() {
        let fake = world();
        let dir = TempDir::new();
        let (presets, id) = library(&dir);
        let preset = presets.get(&id).unwrap();
        let mut tracker = dir.tracker();

        fake.fail_next(Call::AppendRule, Fault::PolkitDenied);
        let refused = apply_plain(&fake, &dir, preset);
        assert!(refused.is_err());
        tracker.applied(&id, &refused).unwrap();
        assert_eq!(tracker.active(), None);

        let done = apply_plain(&fake, &dir, preset);
        assert!(done.is_ok());
        tracker.applied(&id, &done).unwrap();
        assert_eq!(tracker.active(), Some(id.as_str()));
        // never in the user's state file: the Helper keeps it
        assert_eq!(dir.tracker().active(), None);
        tracker.listed(Some(live_lines(&fake)), &mut presets.clone());
        assert_eq!(tracker.status(&presets), Status::Active);
    }

    #[test]
    fn applying_never_writes_the_rule_file_directly() {
        // the fake's rule file changes only through its own saves, one per append and remove
        let fake = world();
        let dir = TempDir::new();
        let (presets, id) = library(&dir);
        let saves = fake.save_count();
        apply_plain(&fake, &dir, presets.get(&id).unwrap()).unwrap();
        assert_eq!(fake.save_count(), saves + 4);
    }
}

/// polkit that says yes and counts the prompts.
#[derive(Default)]
struct Polkit {
    asked: AtomicUsize,
}

impl Polkit {
    fn asked(&self) -> usize {
        self.asked.load(Ordering::Relaxed)
    }
}

impl Authority for Polkit {
    fn allows(&self, _sender: &str) -> impl Future<Output = DaemonResult<bool>> + Send {
        std::future::ready(Ok(false))
    }

    fn may(
        &self,
        _sender: &str,
        _action: &'static str,
    ) -> impl Future<Output = DaemonResult<bool>> + Send {
        std::future::ready(Ok(true))
    }

    fn authorizes(
        &self,
        _sender: &str,
        _details: &Details,
        _interactive: bool,
    ) -> impl Future<Output = DaemonResult<bool>> + Send {
        self.asked.fetch_add(1, Ordering::Relaxed);
        std::future::ready(Ok(true))
    }
}

/// The helper in process, in front of `daemon`, as the service runs it.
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

/// A daemon whose n-th write vanishes, and which records the live rules after every write.
struct Flaky {
    inner: FakeDaemon,
    fail_at: usize,
    writes: AtomicUsize,
    seen: Mutex<Vec<Vec<Rule>>>,
}

impl Flaky {
    fn new(inner: &FakeDaemon, fail_at: usize) -> Self {
        Self {
            inner: inner.clone(),
            fail_at,
            writes: AtomicUsize::new(0),
            seen: Mutex::new(Vec::new()),
        }
    }

    fn arm(&self, call: Call) {
        if self.writes.fetch_add(1, Ordering::Relaxed) == self.fail_at {
            self.inner.fail_next(call, Fault::DaemonVanished);
        }
    }

    fn record(&self) {
        let now = self.inner.rule_file();
        self.seen.lock().expect("not poisoned").push(now);
    }
}

impl Daemon for Flaky {
    fn list_devices(&self, query: &Rule) -> impl Future<Output = DaemonResult<Vec<Device>>> + Send {
        self.inner.list_devices(query)
    }

    async fn apply_device_policy(
        &self,
        device: DeviceHandle,
        target: DeviceTarget,
        permanent: bool,
    ) -> DaemonResult<Option<RuleId>> {
        self.arm(Call::ApplyDevicePolicy);
        self.inner
            .apply_device_policy(device, target, permanent)
            .await
    }

    fn list_rules(
        &self,
        label: Option<&str>,
    ) -> impl Future<Output = DaemonResult<Vec<PolicyRule>>> + Send {
        self.inner.list_rules(label)
    }

    fn list_rule_lines(
        &self,
        label: Option<&str>,
    ) -> impl Future<Output = DaemonResult<Vec<RuleLine>>> + Send {
        self.inner.list_rule_lines(label)
    }

    async fn append_rule(
        &self,
        rule: &Rule,
        position: Position,
        temporary: bool,
    ) -> DaemonResult<RuleId> {
        self.arm(Call::AppendRule);
        let result = self.inner.append_rule(rule, position, temporary).await;
        self.record();
        result
    }

    async fn remove_rule(&self, id: RuleId) -> DaemonResult<()> {
        self.arm(Call::RemoveRule);
        let result = self.inner.remove_rule(id).await;
        self.record();
        result
    }

    fn get_parameter(
        &self,
        name: ParameterName,
    ) -> impl Future<Output = DaemonResult<Parameter>> + Send {
        self.inner.get_parameter(name)
    }

    fn set_parameter(
        &self,
        value: Parameter,
    ) -> impl Future<Output = DaemonResult<Parameter>> + Send {
        self.inner.set_parameter(value)
    }

    fn events(&self) -> impl Future<Output = DaemonResult<Events>> + Send {
        self.inner.events()
    }
}

fn allows(rules: &[Rule]) -> usize {
    rules.iter().filter(|r| r.target() == Target::Allow).count()
}

/// The old set, the new set, or old rules (in order, some removed) followed by new ones (in order).
fn old_then_new(now: &[Rule], old: &[Rule], new: &[Rule]) -> bool {
    let subsequence = |part: &[Rule], of: &[Rule]| {
        let mut rest = of.iter();
        part.iter().all(|r| rest.any(|o| o == r))
    };
    (0..=now.len()).any(|k| subsequence(&now[..k], old) && subsequence(&now[k..], new))
}

mod interruptions {
    use super::*;

    /// Applying "New" over a daemon that vanishes at write `at`, through the helper or not.
    fn interrupted_at(at: usize, through_helper: bool) {
        let fake = world();
        let dir = TempDir::new();
        let (presets, id) = library(&dir);
        let preset = presets.get(&id).unwrap();
        let flaky = Flaky::new(&fake, at);
        let helper = InProcess::new(&flaky);
        let result = block_on(apply(
            &flaky,
            &dir.journal(),
            0,
            (through_helper.then_some(&helper), Via::Rules("New")),
            preset,
            false,
        ));
        let (old, new) = (rules(&OLD), rules(&NEW));
        let mut seen = flaky.seen.lock().expect("not poisoned").clone();
        seen.push(fake.rule_file());
        for now in &seen {
            assert!(
                old_then_new(now, &old, &new),
                "write {at}: {now:?} is not old then new"
            );
            assert!(
                allows(now) >= allows(&old).min(allows(&new)),
                "write {at}: {now:?} has fewer allow rules than either set"
            );
        }
        let mut tracker = dir.tracker();
        tracker.applied(&id, &result).unwrap();
        let Err(failure) = result else {
            assert_eq!(tracker.active(), Some(id.as_str()));
            return;
        };
        assert_eq!(tracker.active(), None, "write {at}");
        fake.start();
        // the interrupted-change page shows until the journal is settled
        let left = block_on(first_run::interrupted(
            &fake,
            &dir.journal(),
            &UsbIds::default(),
            0,
            through_helper,
        ))
        .unwrap();
        assert_eq!(left.is_some(), failure.unfinished(), "write {at}");
        if left.is_some() {
            block_on(first_run::settle(
                &fake,
                &dir.journal(),
                &UsbIds::default(),
                0,
                (Some(&InProcess::new(&fake)), "New", None),
                Resolution::FinishTarget,
                false,
            ))
            .unwrap();
            assert_eq!(live(&fake), strings(&NEW));
            assert_eq!(
                block_on(first_run::interrupted(
                    &fake,
                    &dir.journal(),
                    &UsbIds::default(),
                    0,
                    true
                )),
                Ok(None)
            );
        } else {
            assert_eq!(live(&fake), strings(&OLD));
        }
    }

    /// "Old" is active; applying "New" stops after its two appends; the change is then settled.
    fn settle_unfinished(resolution: Resolution) -> (Tracker, String, String) {
        let fake = world();
        let dir = TempDir::new();
        let (presets, new) = library(&dir);
        let old = presets
            .presets()
            .iter()
            .find(|p| p.name() == "Old")
            .unwrap()
            .id()
            .to_owned();
        let mut tracker = dir.tracker();
        tracker.applied(&old, &Ok::<(), Failure>(())).unwrap();
        tracker.applying(&new).unwrap();
        let flaky = Flaky::new(&fake, 2);
        let result = block_on(apply(
            &flaky,
            &dir.journal(),
            0,
            (None::<&NoHelper>, Via::Rules("New")),
            presets.get(&new).unwrap(),
            false,
        ));
        assert!(
            result.as_ref().is_err_and(Failure::unfinished),
            "{result:?}"
        );
        tracker.applied(&new, &result).unwrap();
        assert_eq!(tracker.active(), Some(old.as_str()));
        fake.start();
        // a restart of the app in between: the note is in the state file, the active preset the
        // Helper's
        let mut tracker = dir.tracker();
        tracker.set_active(Some(old.clone()), true);
        let settled = block_on(first_run::settle(
            &fake,
            &dir.journal(),
            &UsbIds::default(),
            0,
            (None::<&NoHelper>, "New", None),
            resolution,
            false,
        ));
        assert!(settled.is_ok(), "{settled:?}");
        let named = tracker.settled(resolution, settled.is_ok()).unwrap();
        assert_eq!(
            named,
            (resolution == Resolution::FinishTarget).then(|| new.clone()),
            "the preset to name to the Helper"
        );
        assert_eq!(dir.state().value().applying_preset, None);
        (tracker, old, new)
    }

    #[test]
    fn finishing_an_unfinished_apply_makes_its_preset_active() {
        let (tracker, _, new) = settle_unfinished(Resolution::FinishTarget);
        assert_eq!(tracker.active(), Some(new.as_str()));
    }

    #[test]
    fn restoring_after_an_unfinished_apply_keeps_the_active_preset() {
        let (tracker, old, _) = settle_unfinished(Resolution::RestoreOld);
        assert_eq!(tracker.active(), Some(old.as_str()));
    }

    #[test]
    fn every_step_leaves_old_new_or_old_then_new_one_prompt_per_write() {
        for at in 0..7 {
            interrupted_at(at, false);
        }
    }

    #[test]
    fn every_step_leaves_old_new_or_old_then_new_through_the_helper() {
        for at in 0..7 {
            interrupted_at(at, true);
        }
    }
}

mod tracking {
    use super::*;

    /// Marks `id` the way an import does, from another holder of the state file.
    fn mark(dir: &TempDir, tracker: &mut Tracker, id: &str) {
        dir.state().update(|s| s.mark_unreviewed(id)).unwrap();
        tracker.file.refresh();
    }

    #[test]
    fn an_import_marks_its_preset_and_a_delete_drops_the_mark() {
        let dir = TempDir::new();
        let (mut presets, old) = library(&dir);
        let file = dir.0.join("wide.conf");
        std::fs::write(&file, "allow with-interface 03:*:*\n").unwrap();
        let mut state = dir.state();
        let (id, problem) = presets.import_marked(&file, &mut state).unwrap();
        assert_eq!(problem, None);
        assert_eq!(
            dir.state().value().unreviewed_presets,
            std::slice::from_ref(&id)
        );
        // a failed import marks nothing
        let missing = dir.0.join("none.conf");
        assert!(presets.import_marked(&missing, &mut state).is_err());
        assert_eq!(
            dir.state().value().unreviewed_presets,
            std::slice::from_ref(&id)
        );

        let mut tracker = dir.tracker();
        assert_eq!(tracker.unreviewed(), std::slice::from_ref(&id));
        // deleting another preset leaves the mark; deleting this one drops it at once
        presets.delete_unmarking(&old, &mut state).unwrap();
        assert_eq!(
            dir.state().value().unreviewed_presets,
            std::slice::from_ref(&id)
        );
        presets.delete_unmarking(&id, &mut state).unwrap();
        assert_eq!(dir.state().value().unreviewed_presets, Vec::<String>::new());
        assert_eq!(tracker.check(&presets), Ok(()));
        assert_eq!(tracker.unreviewed(), &[] as &[String]);
    }

    #[test]
    fn no_active_preset_is_none_and_unknown_live_rules_are_unknown() {
        let dir = TempDir::new();
        let (presets, id) = library(&dir);
        let mut tracker = dir.tracker();
        assert_eq!(tracker.status(&presets), Status::None);
        tracker.applied(&id, &Ok::<(), Failure>(())).unwrap();
        assert_eq!(tracker.status(&presets), Status::Unknown);
    }

    #[test]
    fn drift_shows_modified_and_save_into_preset_takes_the_live_rules() {
        let dir = TempDir::new();
        let (mut presets, id) = library(&dir);
        let mut tracker = dir.tracker();
        tracker.applied(&id, &Ok::<(), Failure>(())).unwrap();
        tracker.listed(Some(lines(&NEW)), &mut presets);
        assert_eq!(tracker.status(&presets), Status::Active);
        let mut drifted = NEW.to_vec();
        drifted.push("reject id 0000:0001");
        tracker.listed(Some(lines(&drifted)), &mut presets);
        assert_eq!(tracker.status(&presets), Status::Modified);
        let diff = tracker.diff(presets.get(&id).unwrap()).unwrap();
        assert_eq!(diff.removed, strings(&["reject id 0000:0001"]));
        tracker.save_into(&mut presets).unwrap();
        assert_eq!(tracker.status(&presets), Status::Active);
        assert_eq!(
            dir.presets().get(&id).unwrap().text(),
            format!("{}\n", drifted.join("\n"))
        );
    }

    #[test]
    fn an_imported_preset_is_not_reviewed_until_its_first_apply() {
        let dir = TempDir::new();
        let (_, id) = library(&dir);
        let mut tracker = dir.tracker();
        assert_eq!(tracker.unreviewed(), &[] as &[String]);
        mark(&dir, &mut tracker, &id);
        mark(&dir, &mut tracker, &id);
        assert_eq!(tracker.unreviewed(), std::slice::from_ref(&id));
        assert_eq!(
            dir.state().value().unreviewed_presets,
            std::slice::from_ref(&id)
        );

        let failed: Result<(), Failure> = Err(Failure::Paused);
        tracker.applied(&id, &failed).unwrap();
        assert_eq!(
            tracker.unreviewed(),
            std::slice::from_ref(&id),
            "a failed apply reviews nothing"
        );
        tracker.applied(&id, &Ok::<(), Failure>(())).unwrap();
        assert_eq!(tracker.unreviewed(), &[] as &[String]);
        assert_eq!(dir.state().value().unreviewed_presets, Vec::<String>::new());
    }

    #[test]
    fn finishing_an_interrupted_apply_reviews_the_preset_and_undoing_it_does_not() {
        let dir = TempDir::new();
        let (_, id) = library(&dir);
        for (resolution, marked) in [
            (Resolution::FinishTarget, false),
            (Resolution::RestoreOld, true),
        ] {
            let mut tracker = dir.tracker();
            mark(&dir, &mut tracker, &id);
            tracker.applying(&id).unwrap();
            tracker.settled(resolution, true).unwrap();
            assert_eq!(!tracker.unreviewed().is_empty(), marked);
        }
    }

    #[test]
    fn the_mark_goes_with_a_deleted_preset_and_moves_with_an_id() {
        let dir = TempDir::new();
        let (mut presets, id) = library(&dir);
        let mut tracker = dir.tracker();
        mark(&dir, &mut tracker, &id);
        tracker.moved(&id, "other").unwrap();
        assert_eq!(tracker.unreviewed(), ["other".to_owned()]);
        tracker.moved("other", &id).unwrap();
        assert_eq!(tracker.unreviewed(), std::slice::from_ref(&id));
        assert_eq!(tracker.check(&presets), Ok(()));
        assert_eq!(tracker.unreviewed(), std::slice::from_ref(&id));
        presets.delete(&id).unwrap();
        assert_eq!(tracker.check(&presets), Ok(()));
        assert_eq!(tracker.unreviewed(), &[] as &[String]);
    }

    #[test]
    fn a_damaged_preset_keeps_its_mark() {
        let dir = TempDir::new();
        let (_, id) = library(&dir);
        let mut tracker = dir.tracker();
        mark(&dir, &mut tracker, &id);
        std::fs::write(
            dir.0.join("presets").join(format!("{id}.toml")),
            "not toml [",
        )
        .unwrap();
        assert_eq!(tracker.check(&dir.presets()), Ok(()));
        assert_eq!(tracker.unreviewed(), [id]);
    }

    #[test]
    fn a_deleted_or_damaged_active_preset_shows_as_none_and_its_key_is_left_alone() {
        let dir = TempDir::new();
        let (mut presets, id) = library(&dir);
        let mut tracker = dir.tracker();
        tracker.applied(&id, &Ok::<(), Failure>(())).unwrap();
        tracker.listed(Some(lines(&NEW)), &mut presets);
        assert_eq!(tracker.status(&presets), Status::Active);
        std::fs::write(
            dir.0.join("presets").join(format!("{id}.toml")),
            "not toml [",
        )
        .unwrap();
        let reread = dir.presets();
        assert_eq!(tracker.check(&reread), Ok(()));
        assert_eq!(tracker.status(&reread), Status::None);
        assert_eq!(tracker.shown(&reread), None);
        assert_eq!(tracker.active(), Some(id.as_str()), "the Helper's key");

        let old = presets.presets()[0].id().to_owned();
        tracker.set_active(Some(old.clone()), true);
        presets.delete(&old).unwrap();
        assert_eq!(tracker.check(&presets), Ok(()));
        assert_eq!(tracker.status(&presets), Status::None);
    }

    #[test]
    fn without_the_helper_there_is_no_active_preset() {
        let dir = TempDir::new();
        let (mut presets, id) = library(&dir);
        let mut tracker = Tracker::new(dir.state());
        tracker.listed(Some(lines(&NEW)), &mut presets);
        tracker.applied(&id, &Ok::<(), Failure>(())).unwrap();
        assert_eq!(tracker.active(), None);
        assert_eq!(tracker.status(&presets), Status::None);
        assert!(!tracker.adopt(&presets, &id), "nobody keeps it");
        tracker.set_active(Some(id.clone()), false);
        assert_eq!(tracker.active(), None);
        assert_eq!(tracker.status(&presets), Status::None);
        assert_eq!(
            tracker.save_into(&mut presets),
            Err(crate::presets::Error::NotFound)
        );
        tracker.applying(&id).unwrap();
        assert_eq!(tracker.settled(Resolution::FinishTarget, true), Ok(None));
        assert_eq!(tracker.active(), None);
        // an Allow always has no preset to go into
        tracker.allow_always_started(&presets);
        tracker.allow_always_ended(true);
        let mut added = NEW.to_vec();
        added.push("allow id 1111:2222");
        assert_eq!(
            tracker.listed(Some(lines(&added)), &mut presets),
            Heard::Nothing
        );
    }

    #[test]
    fn saving_the_live_policy_as_a_preset_is_offered_until_one_equals_it() {
        let dir = TempDir::new();
        let (mut presets, _) = library(&dir);
        let mut tracker = dir.tracker();
        assert!(
            !tracker.offers_save(&presets),
            "the live rules are not known"
        );
        let live = ["allow id 1111:2222"];
        tracker.listed(Some(lines(&live)), &mut presets);
        assert!(tracker.offers_save(&presets));
        let id = presets
            .create("Now", &tracker.live_text().unwrap())
            .unwrap();
        assert!(tracker.adopt(&presets, &id));
        assert_eq!(tracker.status(&presets), Status::Active);
        assert!(!tracker.offers_save(&presets));
        let other = presets
            .presets()
            .iter()
            .find(|p| p.name() == "Old")
            .unwrap()
            .id()
            .to_owned();
        assert!(!tracker.adopt(&presets, &other));
        assert_eq!(tracker.active(), Some(id.as_str()));
    }
}

mod allow_always {
    use super::*;

    const ADDED: &str = "allow id 1111:2222";

    fn active(dir: &TempDir) -> (Presets, String, Tracker) {
        let (mut presets, id) = library(dir);
        let mut tracker = dir.tracker();
        tracker.applied(&id, &Ok::<(), Failure>(())).unwrap();
        tracker.listed(Some(lines(&NEW)), &mut presets);
        (presets, id, tracker)
    }

    #[test]
    fn a_disabled_rule_stays_disabled_when_its_rule_goes_in() {
        use crate::rule::{Line, parse_rule};
        let dir = TempDir::new();
        let (mut presets, id, mut tracker) = active(&dir);
        let mut document = presets.get(&id).unwrap().document().clone();
        document
            .lines
            .insert(1, Line::Disabled(parse_rule("allow id 9999:9999").unwrap()));
        presets.set_document(&id, document).unwrap();
        // a disabled rule does not make the preset modified
        assert_eq!(tracker.status(&presets), Status::Active);
        tracker.allow_always_started(&presets);
        tracker.allow_always_ended(true);
        let after = [KEYBOARD, ADDED, "allow id 046d:c077", "allow id 0781:5567"];
        assert_eq!(
            tracker.listed(Some(lines(&after)), &mut presets),
            Heard::Absorbed
        );
        let saved = dir.presets();
        let preset = saved.get(&id).unwrap();
        assert_eq!(preset.disabled_count(), 1);
        assert_eq!(preset.rule_count(), 4);
        assert_eq!(tracker.status(&presets), Status::Active);
    }

    #[test]
    fn its_rule_goes_into_an_active_preset_that_is_not_modified() {
        let dir = TempDir::new();
        let (mut presets, id, mut tracker) = active(&dir);
        tracker.allow_always_started(&presets);
        tracker.allow_always_ended(true);
        // a listing made before the rule was written comes first
        assert_eq!(
            tracker.listed(Some(lines(&NEW)), &mut presets),
            Heard::Nothing
        );
        let after = [KEYBOARD, ADDED, "allow id 046d:c077", "allow id 0781:5567"];
        assert_eq!(
            tracker.listed(Some(lines(&after)), &mut presets),
            Heard::Absorbed
        );
        assert_eq!(tracker.status(&presets), Status::Active);
        assert!(equals(dir.presets().get(&id).unwrap(), &lines(&after)));
    }

    #[test]
    fn a_replaced_block_rule_is_replaced_in_the_preset_too() {
        let dir = TempDir::new();
        let mut presets = dir.presets();
        let id = presets
            .create(
                "Blocks",
                "block id 9999:9999 hash \"abc\"\nallow id 0001:0001\n",
            )
            .unwrap();
        let mut tracker = dir.tracker();
        tracker.applied(&id, &Ok::<(), Failure>(())).unwrap();
        let before = presets
            .get(&id)
            .unwrap()
            .rules()
            .map(ToString::to_string)
            .collect::<Vec<_>>();
        let before: Vec<&str> = before.iter().map(String::as_str).collect();
        tracker.listed(Some(lines(&before)), &mut presets);
        tracker.allow_always_started(&presets);
        tracker.allow_always_ended(true);
        let after = [before[1], "allow id 9999:9999"];
        assert_eq!(
            tracker.listed(Some(lines(&after)), &mut presets),
            Heard::Absorbed
        );
        assert_eq!(tracker.status(&presets), Status::Active);
    }

    const WRITTEN: &str = "# my desk\n\nblock hash \"abc\" id 9999:9999 # that stick\n# input\nallow with-interface 03:*:* id 046d:* # mice\nallow name \"Hub\" id 05e3:0610\n\n# the end\n";
    const LISTED: [&str; 3] = [
        "block id 9999:9999 hash \"abc\"",
        "allow id 046d:* with-interface 03:*:*",
        "allow id 05e3:0610 name \"Hub\"",
    ];

    /// The preset `WRITTEN`, active, with the daemon listing it.
    fn written(dir: &TempDir) -> (Presets, String, Tracker) {
        let mut presets = dir.presets();
        let id = presets.create("Desk", WRITTEN).unwrap();
        assert_eq!(presets.get(&id).unwrap().text(), WRITTEN);
        let mut tracker = dir.tracker();
        tracker.applied(&id, &Ok::<(), Failure>(())).unwrap();
        tracker.listed(Some(lines(&LISTED)), &mut presets);
        assert_eq!(tracker.status(&presets), Status::Active);
        tracker.allow_always_started(&presets);
        tracker.allow_always_ended(true);
        (presets, id, tracker)
    }

    // #129: the preset keeps its comments, its blank lines and the way its rules are written
    #[test]
    fn only_the_added_rules_line_is_written_into_the_preset() {
        for (at, expected) in [
            (
                0,
                WRITTEN.replace("block hash", &format!("{ADDED}\nblock hash")),
            ),
            (
                2,
                WRITTEN.replace("allow name", &format!("{ADDED}\nallow name")),
            ),
            // after the last rule, before what closes the file
            (3, WRITTEN.replace("0610\n", &format!("0610\n{ADDED}\n"))),
        ] {
            let dir = TempDir::new();
            let (mut presets, id, mut tracker) = written(&dir);
            let mut after = LISTED.to_vec();
            after.insert(at, ADDED);
            assert_eq!(
                tracker.listed(Some(lines(&after)), &mut presets),
                Heard::Absorbed
            );
            assert_eq!(dir.presets().get(&id).unwrap().text(), expected, "at {at}");
            assert_eq!(tracker.status(&presets), Status::Active);
        }
    }

    #[test]
    fn a_replaced_block_rule_takes_only_its_own_line_with_it() {
        let dir = TempDir::new();
        let (mut presets, id, mut tracker) = written(&dir);
        let after = [LISTED[1], LISTED[2], "allow id 9999:9999 hash \"abc\""];
        assert_eq!(
            tracker.listed(Some(lines(&after)), &mut presets),
            Heard::Absorbed
        );
        assert_eq!(
            dir.presets().get(&id).unwrap().text(),
            "# my desk\n\n# input\nallow with-interface 03:*:* id 046d:* # mice\nallow name \"Hub\" id 05e3:0610\nallow id 9999:9999 hash \"abc\"\n\n# the end\n"
        );
        assert_eq!(tracker.status(&presets), Status::Active);
    }

    #[test]
    fn a_modified_preset_takes_nothing() {
        let dir = TempDir::new();
        let (mut presets, id, mut tracker) = active(&dir);
        let mut drifted = NEW.to_vec();
        drifted.push("reject id 0000:0001");
        tracker.listed(Some(lines(&drifted)), &mut presets);
        tracker.allow_always_started(&presets);
        tracker.allow_always_ended(true);
        let mut after = drifted.clone();
        after.push(ADDED);
        assert_eq!(
            tracker.listed(Some(lines(&after)), &mut presets),
            Heard::Nothing
        );
        assert_eq!(tracker.status(&presets), Status::Modified);
        assert_eq!(dir.presets().get(&id).unwrap().rule_count(), 3);
    }

    #[test]
    fn drift_from_another_tool_is_never_absorbed() {
        let dir = TempDir::new();
        let (mut presets, id, mut tracker) = active(&dir);
        tracker.allow_always_started(&presets);
        tracker.allow_always_ended(true);
        // a block rule appended with the CLI meanwhile, not the allow rule
        let mut after = NEW.to_vec();
        after.push("block id 0000:0001");
        assert_eq!(
            tracker.listed(Some(lines(&after)), &mut presets),
            Heard::Nothing
        );
        assert_eq!(tracker.status(&presets), Status::Modified);
        // and with nothing armed, an allow rule from the CLI is drift too
        let mut presets = dir.presets();
        tracker.listed(Some(lines(&NEW)), &mut presets);
        let mut cli = NEW.to_vec();
        cli.push(ADDED);
        assert_eq!(
            tracker.listed(Some(lines(&cli)), &mut presets),
            Heard::Nothing
        );
        assert_eq!(tracker.status(&presets), Status::Modified);
        assert_eq!(dir.presets().get(&id).unwrap().rule_count(), 3);
    }

    #[test]
    fn an_allow_always_that_changed_nothing_disarms() {
        let dir = TempDir::new();
        let (mut presets, _, mut tracker) = active(&dir);
        tracker.allow_always_started(&presets);
        tracker.allow_always_ended(false);
        let mut cli = NEW.to_vec();
        cli.push(ADDED);
        assert_eq!(
            tracker.listed(Some(lines(&cli)), &mut presets),
            Heard::Nothing
        );
    }
}

/// The active preset over the helper's store (ADR 0020).
mod with_store {
    use super::*;
    use crate::presets::Saved;

    const ADDED: &str = "allow id 1111:2222";

    fn stored(dir: &TempDir, rules: &[&str]) -> Presets {
        let saved = Saved {
            presets: vec![Preset::from_text(
                "home",
                "Home",
                &format!("{}\n", rules.join("\n")),
            )],
            damaged: Vec::new(),
        };
        Presets::open_with(
            Some(dir.0.join("presets")),
            Some(saved),
            Some(dir.0.join("state.toml")),
        )
    }

    #[test]
    fn the_active_preset_is_compared_with_its_saved_copy_not_its_draft() {
        let dir = TempDir::new();
        let mut presets = stored(&dir, &NEW);
        let mut tracker = dir.tracker();
        tracker.applied("home", &Ok::<(), Failure>(())).unwrap();
        tracker.listed(Some(lines(&NEW)), &mut presets);
        assert_eq!(tracker.status(&presets), Status::Active);
        presets.set_rules("home", "allow id 1111:2222\n").unwrap();
        assert!(presets.unsaved("home"));
        assert_eq!(
            tracker.status(&presets),
            Status::Active,
            "the draft is not applied"
        );
        tracker.listed(Some(lines(&["allow id 1111:2222"])), &mut presets);
        assert_eq!(tracker.status(&presets), Status::Modified);
    }

    #[test]
    fn save_into_preset_writes_the_draft_only() {
        let dir = TempDir::new();
        let mut presets = stored(&dir, &NEW);
        let mut tracker = dir.tracker();
        tracker.applied("home", &Ok::<(), Failure>(())).unwrap();
        tracker.listed(Some(lines(&["allow id 1111:2222"])), &mut presets);
        tracker.save_into(&mut presets).unwrap();
        assert!(presets.unsaved("home"));
        assert_eq!(presets.saved_copy("home").unwrap().rule_count(), NEW.len());
        assert_eq!(
            tracker.status(&presets),
            Status::Modified,
            "until it is saved"
        );
    }

    #[test]
    fn a_draft_never_saved_stays_active_and_follows_the_id_the_store_gave_it() {
        let dir = TempDir::new();
        let id = dir
            .presets()
            .create("Home", &format!("{}\n", NEW.join("\n")))
            .unwrap();
        let mut presets = Presets::open_with(
            Some(dir.0.join("presets")),
            Some(Saved::default()),
            Some(dir.0.join("state.toml")),
        );
        let mut tracker = dir.tracker();
        tracker.applied(&id, &Ok::<(), Failure>(())).unwrap();
        assert_eq!(tracker.check(&presets), Ok(()), "a draft is still a preset");
        tracker.listed(Some(lines(&NEW)), &mut presets);
        assert_eq!(tracker.status(&presets), Status::Active);
        tracker.applying(&id).unwrap();
        tracker.moved(&id, "home-2").unwrap();
        assert_eq!(
            dir.state().value().applying_preset.as_deref(),
            Some("home-2")
        );
        assert_eq!(
            tracker.active(),
            Some(id.as_str()),
            "the active preset is the Helper's, which names it again"
        );
    }

    #[test]
    fn an_unfinished_apply_follows_a_moved_preset_too() {
        let dir = TempDir::new();
        let mut tracker = dir.tracker();
        tracker.applying("home").unwrap();
        tracker.moved("home", "home-2").unwrap();
        assert_eq!(
            dir.state().value().applying_preset.as_deref(),
            Some("home-2")
        );
    }

    #[test]
    fn allow_always_leaves_a_draft_that_differs_from_the_saved_copy_alone() {
        let dir = TempDir::new();
        let mut presets = stored(&dir, &NEW);
        let mut tracker = dir.tracker();
        tracker.applied("home", &Ok::<(), Failure>(())).unwrap();
        tracker.listed(Some(lines(&NEW)), &mut presets);
        // the draft has another order: a place found in the saved copy would be wrong in it
        let mut reordered = NEW.to_vec();
        reordered.reverse();
        presets
            .set_rules("home", &format!("{}\n", reordered.join("\n")))
            .unwrap();
        tracker.allow_always_started(&presets);
        tracker.allow_always_ended(true);
        let after = [KEYBOARD, ADDED, "allow id 046d:c077", "allow id 0781:5567"];
        assert_eq!(
            tracker.listed(Some(lines(&after)), &mut presets),
            Heard::Nothing
        );
        assert_eq!(presets.get("home").unwrap().rule_count(), NEW.len());
        assert_eq!(
            tracker.status(&presets),
            Status::Modified,
            "until it is saved"
        );
    }

    #[test]
    fn allow_always_goes_into_a_draft_with_the_saved_rules_and_shows_modified_until_save() {
        let dir = TempDir::new();
        let mut presets = stored(&dir, &NEW);
        let mut tracker = dir.tracker();
        tracker.applied("home", &Ok::<(), Failure>(())).unwrap();
        tracker.listed(Some(lines(&NEW)), &mut presets);
        tracker.allow_always_started(&presets);
        tracker.allow_always_ended(true);
        let after = [KEYBOARD, ADDED, "allow id 046d:c077", "allow id 0781:5567"];
        assert_eq!(
            tracker.listed(Some(lines(&after)), &mut presets),
            Heard::Absorbed
        );
        assert!(presets.unsaved("home"));
        assert_eq!(tracker.status(&presets), Status::Modified);
    }

    #[test]
    fn the_helpers_active_preset_whose_rules_differ_from_the_live_ones_is_modified() {
        let dir = TempDir::new();
        let mut presets = stored(&dir, &NEW);
        let mut tracker = dir.tracker();
        tracker.set_active(Some("home".to_owned()), true);
        tracker.listed(Some(lines(&["allow id 1111:2222"])), &mut presets);
        assert_eq!(tracker.active(), Some("home"));
        assert_eq!(tracker.status(&presets), Status::Modified);
        tracker.listed(Some(lines(&NEW)), &mut presets);
        assert_eq!(tracker.status(&presets), Status::Active);
    }

    #[test]
    fn the_save_review_compares_the_draft_with_the_saved_copy() {
        let dir = TempDir::new();
        let mut presets = stored(&dir, &NEW);
        assert_eq!(presets.save_diff("home"), None, "no draft");
        presets
            .set_rules("home", &format!("{}\n{ADDED}\n", NEW[1..].join("\n")))
            .unwrap();
        let review = presets.save_diff("home").unwrap();
        assert_eq!(review.added, strings(&[ADDED]));
        assert_eq!(review.removed, strings(&[NEW[0]]));
        let id = presets.create("Office", &format!("{ADDED}\n")).unwrap();
        let review = presets.save_diff(&id).unwrap();
        assert_eq!(
            review.added,
            strings(&[ADDED]),
            "a new preset adds every rule"
        );
        assert_eq!(review.removed.len(), 0);
    }

    #[test]
    fn an_active_saved_preset_and_its_mark_survive_while_the_store_is_not_known() {
        let dir = TempDir::new();
        let presets = stored(&dir, &NEW);
        let mut tracker = dir.tracker();
        tracker.applied("home", &Ok::<(), Failure>(())).unwrap();
        dir.state().update(|s| s.mark_unreviewed("home")).unwrap();
        assert_eq!(tracker.check(&presets), Ok(()));
        let unknown =
            Presets::open_unknown(Some(dir.0.join("presets")), Some(dir.0.join("state.toml")));
        assert!(!unknown.store_known());
        assert_eq!(tracker.check(&unknown), Ok(()));
        assert_eq!(tracker.active(), Some("home"));
        assert_eq!(tracker.unreviewed(), ["home"]);
        // once known and gone, it goes
        let gone = Presets::open_with(
            Some(dir.0.join("presets")),
            Some(Saved::default()),
            Some(dir.0.join("state.toml")),
        );
        assert_eq!(tracker.check(&gone), Ok(()));
        assert_eq!(tracker.unreviewed().len(), 0);
        assert_eq!(tracker.status(&gone), Status::None);
    }
}

#[test]
fn the_text_logged_for_an_apply_failure_holds_no_rule_or_serial() {
    let failure = Failure::Change(crate::first_run::Failure::Rejected {
        rule: "allow id 1234:5678 serial \"SECRET\"".to_owned(),
        reason: "no such parent".to_owned(),
        unfinished: false,
    });
    assert_eq!(failure.raw(), "the daemon refused a rule: no such parent");
    assert_eq!(Failure::Paused.raw(), "");
}
