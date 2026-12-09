//! The first-run steps against a [`FakeDaemon`] that starts as `USBGuard` does on a fresh install: no
//! rules, `ImplicitPolicyTarget=block`, so every connected device is blocked.

#![expect(clippy::string_slice, reason = "the test strings are ASCII")]

use std::future::{Future, ready};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use futures_executor::block_on;

use super::*;
use crate::daemon::{Call, DeviceTarget, Events, Failure as Fault, FakeDaemon, PluggedDevice};
use crate::rule::{InterfaceType, parse_rule};

/// No helper: one password prompt per write.
const PER_WRITE: (Option<&crate::protect::HelperClient>, &str) = (None, "");
/// [`PER_WRITE`] for [`settle`], which may also name the preset an apply was moving to.
const SETTLE_PER_WRITE: (Option<&crate::protect::HelperClient>, &str, Option<&str>) =
    (None, "", None);

/// A directory that goes away with the test.
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        Self(std::env::temp_dir().join(format!(
            "usbguard-gui-first-run-{}-{}",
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

/// The devices of a laptop with a dock-less desk: its root hub, a built-in keyboard and camera, an
/// external mouse and a flash drive.
struct World {
    fake: FakeDaemon,
    hub: DeviceHandle,
    keyboard: DeviceHandle,
    camera: DeviceHandle,
    mouse: DeviceHandle,
    flash: DeviceHandle,
}

/// A root hub as the daemon lists one: its serial is the controller's address, its parent hash the
/// hash of the controller's sysfs path (no device has it), its connect type empty. The other
/// devices of [`PluggedDevice::new`] are behind it.
fn root_hub() -> PluggedDevice {
    let mut hub = PluggedDevice::new(0x1d6b, 0x0002, "xHCI Host Controller");
    hub.serial = "0000:00:14.0".to_owned();
    hub.hash = "hash-root-hub".to_owned();
    hub.parent_hash = "hash-of-the-controller-path".to_owned();
    hub.port = "usb1".to_owned();
    hub.interfaces = vec![InterfaceType::Protocol(9, 0, 0)];
    hub.connect_type = String::new();
    hub
}

fn world() -> World {
    let fake = FakeDaemon::new();
    let mut keyboard = PluggedDevice::new(0x0001, 0x0001, "Built-in Keyboard");
    keyboard.connect_type = "hardwired".to_owned();
    let mut camera = PluggedDevice::new(0x0002, 0x0002, "Built-in Camera");
    camera.interfaces = vec![InterfaceType::Class(0x0e)];
    camera.connect_type = "hardwired".to_owned();
    let mut mouse = PluggedDevice::new(0x046d, 0xc077, "USB Mouse");
    mouse.interfaces = vec![InterfaceType::Protocol(3, 1, 2)];
    let mut flash = PluggedDevice::new(0x0781, 0x5567, "Flash");
    flash.interfaces = vec![InterfaceType::Protocol(8, 6, 80)];
    World {
        hub: fake.plug(root_hub()),
        keyboard: fake.plug(keyboard),
        camera: fake.plug(camera),
        mouse: fake.plug(mouse),
        flash: fake.plug(flash),
        fake,
    }
}

fn listed(fake: &FakeDaemon) -> Vec<Device> {
    let mut devices = block_on(fake.list_devices(&Rule::new(Target::Match))).unwrap();
    devices.sort_by_key(|d| d.handle);
    devices
}

fn target_of(fake: &FakeDaemon, handle: DeviceHandle) -> DeviceTarget {
    listed(fake)
        .iter()
        .find(|d| d.handle == handle)
        .unwrap()
        .target
}

fn ids() -> UsbIds {
    UsbIds::default()
}

#[test]
fn external_and_storage_devices_are_called_out_and_unchecked() {
    let w = world();
    let found = candidates(&listed(&w.fake), &ids());
    let by = |h: DeviceHandle| found.iter().find(|c| c.row.handle == h).unwrap();

    let hub = by(w.hub);
    assert!(hub.required && !hub.external && hub.checked_by_default());
    // soldered inside: checked
    for internal in [w.keyboard, w.camera] {
        let c = by(internal);
        assert!(!c.external && !c.storage && c.checked_by_default());
        assert_eq!(c.call_out(), None);
    }
    // in a port the user can plug into
    let mouse = by(w.mouse);
    assert!(mouse.external && !mouse.storage && !mouse.checked_by_default());
    assert_eq!(mouse.call_out(), Some(CallOut::External));
    assert_eq!(hub.call_out(), Some(CallOut::Always));
    assert!(!CallOut::Always.warns());
    // external storage is both
    let flash = by(w.flash);
    assert!(flash.external && flash.storage && !flash.checked_by_default());
    assert_eq!(flash.call_out(), Some(CallOut::ExternalStorage));
    assert!(CallOut::ExternalStorage.warns());
    // the checked ones come first
    let order: Vec<bool> = found.iter().map(Candidate::called_out).collect();
    assert_eq!(order, [false, false, false, true, true]);
}

#[test]
fn a_device_without_a_connect_type_is_external_and_storage_is_called_out_anywhere() {
    let fake = FakeDaemon::new();
    let mut unknown = PluggedDevice::new(0x0003, 0x0003, "No attribute");
    unknown.connect_type = String::new();
    let mut card = PluggedDevice::new(0x0004, 0x0004, "Card reader");
    card.interfaces = vec![InterfaceType::Protocol(8, 6, 80)];
    card.connect_type = "hardwired".to_owned();
    let _ = (fake.plug(unknown), fake.plug(card));
    let found = candidates(&listed(&fake), &ids());
    let by_name = |n: &str| found.iter().find(|c| c.row.name == n).unwrap();
    assert!(by_name("No attribute").external);
    let card = by_name("Card reader");
    assert!(!card.external && card.storage && !card.checked_by_default());
    assert_eq!(card.call_out(), Some(CallOut::Storage));
}

#[test]
fn an_unchecked_device_gets_no_rule_and_a_root_hub_always_does() {
    let w = world();
    let devices = listed(&w.fake);
    let texts: Vec<String> = rules_for(&devices, &[w.keyboard])
        .iter()
        .map(ToString::to_string)
        .collect();
    assert_eq!(texts.len(), 2);
    assert!(texts.iter().any(|t| t.contains("1d6b:0002")));
    assert!(texts.iter().any(|t| t.contains("0001:0001")));
    assert!(!texts.iter().any(|t| t.contains("0781:5567")));
    assert!(!texts.iter().any(|t| t.contains("046d:c077")));
    // a handle that is not connected is no choice at all
    assert_eq!(rules_for(&devices, &[DeviceHandle(999)]).len(), 1);
}

#[test]
fn a_root_hub_is_the_hub_whose_parent_is_no_listed_device() {
    let fake = FakeDaemon::new();
    let root = fake.plug(root_hub());
    let mut behind = PluggedDevice::new(0x05e3, 0x0608, "USB2.0 Hub");
    behind.interfaces = vec![InterfaceType::Protocol(9, 0, 1)];
    behind.hash = "hash-desk-hub".to_owned();
    let behind = fake.plug(behind);
    let mut keyboard = PluggedDevice::new(0x0001, 0x0001, "Keyboard");
    keyboard.parent_hash = "hash-desk-hub".to_owned();
    let keyboard = fake.plug(keyboard);
    let devices = listed(&fake);
    // as the daemon prints it: a parent hash that is the hash of no device
    assert!(
        devices[0]
            .rule
            .to_string()
            .contains("parent-hash \"hash-of-the-controller-path\"")
    );

    let found = candidates(&devices, &ids());
    let by = |h: DeviceHandle| found.iter().find(|c| c.row.handle == h).unwrap();
    let hub = by(root);
    assert!(hub.required && !hub.external && hub.checked_by_default());
    // a hub in a port is a choice like any other device
    let desk = by(behind);
    assert!(!desk.required && desk.external && !desk.checked_by_default());
    assert!(!by(keyboard).required);

    // nothing ticked: the root hub alone
    let texts: Vec<String> = rules_for(&devices, &[])
        .iter()
        .map(ToString::to_string)
        .collect();
    assert_eq!(texts.len(), 1);
    assert!(texts[0].starts_with("allow id 1d6b:0002 serial \"0000:00:14.0\""));
}

#[test]
fn a_hub_whose_device_rule_has_no_parent_hash_is_a_root_hub_too() {
    let mut hub = root_hub();
    hub.parent_hash = String::new();
    let fake = FakeDaemon::new();
    let _ = fake.plug(hub);
    assert!(candidates(&listed(&fake), &ids())[0].required);
}

#[test]
fn load_offers_choices_only_for_an_empty_policy() {
    let w = world();
    assert_eq!(block_on(load(&w.fake, &ids())).unwrap().len(), 5);
    let rich = FakeDaemon::new().with_rule_file(vec![parse_rule("allow id 046d:c31c").unwrap()]);
    assert_eq!(block_on(load(&rich, &ids())), Err(Failure::NotEmpty));
}

#[test]
fn a_review_counts_the_prompts_and_sees_a_lockout() {
    let w = world();
    let checked = [w.keyboard, w.camera];
    let review = block_on(review(&w.fake, &ids(), 0, false, &checked)).unwrap();
    assert_eq!(review.rules.len(), 3);
    // three rules and three devices to allow now
    assert_eq!(review.prompts, 6);
    let through_helper = block_on(super::review(&w.fake, &ids(), 0, true, &checked)).unwrap();
    assert_eq!(
        through_helper.prompts, 1,
        "the helper writes it all behind one prompt"
    );
    assert_eq!(review.lockout, None);
    assert_eq!(w.fake.save_count(), 0);

    // only the external mouse as input, and it is not checked
    let none = block_on(super::review(&w.fake, &ids(), 0, false, &[w.camera])).unwrap();
    let names = none.lockout.expect("no keyboard or mouse would work");
    assert!(names.contains(&"Built-in Keyboard".to_owned()));
    assert_eq!(w.fake.save_count(), 0);

    // a built-in keyboard the daemon never sees keeps the machine usable
    let kept = block_on(super::review(&w.fake, &ids(), 1, false, &[w.camera])).unwrap();
    assert_eq!(kept.lockout, None);
}

/// A root hub, a hub in one of its ports and the only keyboard behind that hub.
fn behind_a_desk_hub() -> (FakeDaemon, DeviceHandle, DeviceHandle) {
    let fake = FakeDaemon::new();
    let _ = fake.plug(root_hub());
    let mut desk = PluggedDevice::new(0x05e3, 0x0608, "USB2.0 Hub");
    desk.interfaces = vec![InterfaceType::Protocol(9, 0, 1)];
    desk.hash = "hash-desk-hub".to_owned();
    let desk = fake.plug(desk);
    let mut keyboard = PluggedDevice::new(0x046d, 0xc31c, "Keyboard");
    keyboard.parent_hash = "hash-desk-hub".to_owned();
    let keyboard = fake.plug(keyboard);
    (fake, desk, keyboard)
}

// The kernel never enumerates what is behind a hub that is not authorized.
#[test]
fn a_keyboard_whose_hub_is_not_ticked_is_a_lockout() {
    let (fake, desk, keyboard) = behind_a_desk_hub();
    let alone = block_on(review(&fake, &ids(), 0, false, &[keyboard])).unwrap();
    assert_eq!(alone.lockout, Some(vec!["Keyboard".to_owned()]));
    let with_hub = block_on(review(&fake, &ids(), 0, false, &[desk, keyboard])).unwrap();
    assert_eq!(with_hub.lockout, None);

    let dir = TempDir::new();
    let result = block_on(generate(
        &fake,
        &dir.store(),
        &ids(),
        0,
        PER_WRITE,
        &[keyboard],
    ));
    assert_eq!(result, Err(Failure::Lockout(vec!["Keyboard".to_owned()])));
    assert_eq!(fake.save_count(), 0);
}

#[test]
fn generating_writes_the_rules_over_the_daemon_and_allows_the_present_devices() {
    let w = world();
    let dir = TempDir::new();
    let outcome = block_on(generate(
        &w.fake,
        &dir.store(),
        &ids(),
        0,
        PER_WRITE,
        &[w.keyboard, w.camera],
    ))
    .unwrap();
    assert_eq!(outcome.appended, 3);
    assert_eq!(outcome.devices_updated, 3);
    assert_eq!(outcome.prompts, 6);
    assert_eq!(w.fake.rule_file().len(), 3);
    assert_eq!(target_of(&w.fake, w.hub), DeviceTarget::Allow);
    assert_eq!(target_of(&w.fake, w.keyboard), DeviceTarget::Allow);
    assert_eq!(target_of(&w.fake, w.camera), DeviceTarget::Allow);
    // nothing was trusted silently
    assert_eq!(target_of(&w.fake, w.mouse), DeviceTarget::Block);
    assert_eq!(target_of(&w.fake, w.flash), DeviceTarget::Block);
    assert_eq!(dir.store().read(), Ok(None));
    // and a restart keeps working: the rules decide
    w.fake.restart();
    let allowed = listed(&w.fake)
        .iter()
        .filter(|d| d.target == DeviceTarget::Allow)
        .count();
    assert_eq!(allowed, 3);
}

#[test]
fn a_policy_that_has_rules_is_never_replaced() {
    let w = world();
    w.fake.stop();
    let rules = vec![parse_rule("allow id 046d:c31c").unwrap()];
    let fake = FakeDaemon::new().with_rule_file(rules.clone());
    let dir = TempDir::new();
    let result = block_on(generate(
        &fake,
        &dir.store(),
        &ids(),
        0,
        PER_WRITE,
        &[DeviceHandle(1)],
    ));
    assert_eq!(result, Err(Failure::NotEmpty));
    assert_eq!(fake.rule_file(), rules);
    assert_eq!(fake.save_count(), 0);
}

#[test]
fn a_lockout_stops_the_change_before_any_write() {
    let w = world();
    let dir = TempDir::new();
    let result = block_on(generate(
        &w.fake,
        &dir.store(),
        &ids(),
        0,
        PER_WRITE,
        &[w.camera],
    ));
    let Err(Failure::Lockout(names)) = result else {
        panic!("expected a lock-out, got {result:?}");
    };
    assert_eq!(
        names,
        ["Built-in Keyboard".to_owned(), "USB Mouse".to_owned()]
    );
    assert_eq!(w.fake.save_count(), 0);
    assert_eq!(dir.store().read(), Ok(None));
}

#[test]
fn nothing_chosen_and_no_root_hub_writes_nothing() {
    let fake = FakeDaemon::new();
    let _ = fake.plug(PluggedDevice::new(1, 1, "Keyboard"));
    let dir = TempDir::new();
    assert_eq!(
        block_on(generate(&fake, &dir.store(), &ids(), 0, PER_WRITE, &[])),
        Err(Failure::NothingChosen)
    );
}

#[test]
fn a_refused_first_prompt_changes_nothing() {
    let w = world();
    let dir = TempDir::new();
    w.fake.fail_next(Call::AppendRule, Fault::PolkitDenied);
    let result = block_on(generate(
        &w.fake,
        &dir.store(),
        &ids(),
        0,
        PER_WRITE,
        &[w.keyboard],
    ));
    let failure = result.unwrap_err();
    assert_eq!(failure.key(), "denied");
    assert!(!failure.unfinished());
    assert_eq!(w.fake.rule_file().len(), 0);
    assert_eq!(dir.store().read(), Ok(None));
    assert_eq!(
        block_on(interrupted(&w.fake, &dir.store(), &ids(), 0, false)),
        Ok(None)
    );
}

#[test]
fn a_denial_half_way_is_found_on_the_next_start_and_settled_either_way() {
    let w = world();
    let dir = TempDir::new();
    // the user had allowed the keyboard by hand
    block_on(
        w.fake
            .apply_device_policy(w.keyboard, DeviceTarget::Allow, false),
    )
    .unwrap();
    // the rules go through, the first device change is refused
    w.fake
        .fail_next(Call::ApplyDevicePolicy, Fault::PolkitDenied);
    let failure = block_on(generate(
        &w.fake,
        &dir.store(),
        &ids(),
        0,
        PER_WRITE,
        &[w.keyboard, w.camera],
    ))
    .unwrap_err();
    assert_eq!(failure.key(), "denied");
    assert!(failure.unfinished());

    let left = block_on(interrupted(&w.fake, &dir.store(), &ids(), 0, false))
        .unwrap()
        .expect("a journal");
    assert_eq!((left.old, left.target), (0, 3));
    assert_eq!(left.live, Live::Target);
    // finishing allows the devices, no new rule; restoring the empty policy would block the keyboard
    assert_eq!(left.finish.prompts, 2);
    assert_eq!(left.finish.lockout, None);
    // three rules to remove, and the keyboard the user allowed goes back to blocked
    assert_eq!(left.restore.prompts, 4);
    assert!(left.restore.lockout.is_some());

    // restoring is refused until the user has seen the lock-out
    let refused = block_on(settle(
        &w.fake,
        &dir.store(),
        &ids(),
        0,
        SETTLE_PER_WRITE,
        Resolution::RestoreOld,
        false,
    ));
    assert!(matches!(refused, Err(Failure::Lockout(_))));
    assert_eq!(w.fake.rule_file().len(), 3);

    block_on(settle(
        &w.fake,
        &dir.store(),
        &ids(),
        0,
        SETTLE_PER_WRITE,
        Resolution::FinishTarget,
        false,
    ))
    .unwrap();
    assert_eq!(target_of(&w.fake, w.keyboard), DeviceTarget::Allow);
    assert_eq!(dir.store().read(), Ok(None));
    assert_eq!(
        block_on(interrupted(&w.fake, &dir.store(), &ids(), 0, false)),
        Ok(None)
    );
}

#[test]
fn restoring_the_old_empty_policy_after_confirming_removes_the_rules() {
    let w = world();
    let dir = TempDir::new();
    w.fake
        .fail_next(Call::ApplyDevicePolicy, Fault::PolkitDenied);
    let _ = block_on(generate(
        &w.fake,
        &dir.store(),
        &ids(),
        0,
        PER_WRITE,
        &[w.keyboard],
    ));
    block_on(settle(
        &w.fake,
        &dir.store(),
        &ids(),
        0,
        SETTLE_PER_WRITE,
        Resolution::RestoreOld,
        true,
    ))
    .unwrap();
    assert_eq!(w.fake.rule_file().len(), 0);
    assert_eq!(dir.store().read(), Ok(None));
}

#[test]
fn a_journal_left_while_generating_stops_a_second_generate() {
    let w = world();
    let dir = TempDir::new();
    w.fake
        .fail_next(Call::ApplyDevicePolicy, Fault::PolkitDenied);
    let _ = block_on(generate(
        &w.fake,
        &dir.store(),
        &ids(),
        0,
        PER_WRITE,
        &[w.keyboard],
    ));
    // the rules are live now, so the policy is no longer empty
    assert_eq!(
        block_on(generate(
            &w.fake,
            &dir.store(),
            &ids(),
            0,
            PER_WRITE,
            &[w.keyboard]
        )),
        Err(Failure::NotEmpty)
    );
}

#[test]
fn a_malformed_journal_is_reported_with_its_file() {
    let w = world();
    let dir = TempDir::new();
    std::fs::create_dir_all(&dir.0).unwrap();
    std::fs::write(dir.0.join(apply::FILE_NAME), "garbage").unwrap();
    let failure = block_on(interrupted(&w.fake, &dir.store(), &ids(), 0, false)).unwrap_err();
    assert_eq!(failure.key(), "journal");
    assert_eq!(
        failure.detail(),
        "the record of the unfinished change could not be used"
    );
}

/// A bus that counts how often the daemon is connected to.
struct Bus {
    availability: Availability,
    connects: AtomicUsize,
}

impl Connector for Bus {
    type Daemon = FakeDaemon;
    type Helper = crate::protect::HelperClient;

    fn helper(&self) -> impl Future<Output = Option<Self::Helper>> + Send {
        ready(None)
    }

    fn availability(&self) -> impl Future<Output = Result<Availability, Error>> + Send {
        ready(Ok(self.availability))
    }

    fn connect(&self) -> impl Future<Output = Result<FakeDaemon, Error>> + Send {
        self.connects.fetch_add(1, Ordering::Relaxed);
        ready(Ok(FakeDaemon::new()))
    }

    fn owner_events(&self) -> impl Future<Output = Result<Events, Error>> + Send {
        let events: Events = Box::pin(futures_util::stream::pending());
        ready(Ok(events))
    }

    fn other_inputs(&self) -> usize {
        0
    }

    fn sleep(&self, _time: std::time::Duration) -> impl Future<Output = ()> + Send {
        ready(())
    }
}

#[test]
fn the_daemon_is_only_connected_to_when_the_bus_says_it_runs() {
    for availability in [Availability::Stopped, Availability::NotInstalled] {
        let bus = Bus {
            availability,
            connects: AtomicUsize::new(0),
        };
        let failure = block_on(open(&bus)).err().expect("not open");
        assert_eq!(failure.key(), "notRunning");
        assert_eq!(bus.connects.load(Ordering::Relaxed), 0);
    }
    let bus = Bus {
        availability: Availability::Running,
        connects: AtomicUsize::new(0),
    };
    assert!(block_on(open(&bus)).is_ok());
    assert_eq!(bus.connects.load(Ordering::Relaxed), 1);
}

#[test]
fn the_page_offers_apply_for_a_reviewed_choice_that_writes_a_rule_and_locks_nobody_out() {
    let review = |rules: &[&str], lockout: Option<Vec<String>>| Review {
        rules: rules.iter().map(|rule| (*rule).to_owned()).collect(),
        prompts: 1,
        lockout,
    };
    let apply = |review: Option<&Review>, busy| {
        Offer::of(review, if busy { Work::Busy } else { Work::Idle }).apply
    };
    let good = review(&["allow id 1d6b:0002"], None);
    assert!(apply(Some(&good), false));
    assert!(!apply(Some(&good), true), "not while a job runs");
    assert!(!apply(None, false), "nothing reviewed yet");
    assert!(!apply(Some(&review(&[], None)), false), "nothing to write");
    let locked = review(&["allow id 1d6b:0002"], Some(vec!["Keyboard".into()]));
    assert!(!apply(Some(&locked), false), "no keyboard would be left");
    // a guard that names nothing stops nothing and warns of nothing
    let unnamed = review(&["allow id 1d6b:0002"], Some(vec![]));
    assert!(apply(Some(&unnamed), false));
    assert_eq!(Offer::of(Some(&unnamed), Work::Idle).lockout, None);
}

#[test]
fn the_page_warns_of_a_lock_out_until_the_rules_are_being_written() {
    let locked = Review {
        rules: vec!["allow id 1d6b:0002".into()],
        prompts: 1,
        lockout: Some(vec!["Keyboard".into()]),
    };
    assert_eq!(
        Offer::of(Some(&locked), Work::Idle).lockout,
        Some(Message::LockoutGenerate {
            names: vec!["Keyboard".into()]
        })
    );
    let writing = Offer::of(Some(&locked), Work::Writing);
    assert_eq!(writing.lockout, None);
    assert!(writing.waiting && !writing.apply && !writing.skip && !writing.choose);
    assert!(!Offer::of(Some(&locked), Work::Busy).waiting);
    assert_eq!(Offer::of(None, Work::Idle).lockout, None);
}

#[test]
fn nothing_is_chosen_or_skipped_while_a_job_runs_and_a_required_device_is_never_a_choice() {
    let candidate = |required| Candidate {
        row: crate::devices::Row::new(
            &Device {
                handle: DeviceHandle(1),
                target: DeviceTarget::Block,
                rule: parse_rule("block id 1d6b:0002").unwrap(),
                unreadable: None,
            },
            &UsbIds::default(),
        ),
        external: false,
        storage: false,
        required,
        rule: String::new(),
    };
    let idle = Offer::of(None, Work::Idle);
    assert!(idle.skip && idle.choose);
    assert!(idle.may_tick(&candidate(false)));
    assert!(!idle.may_tick(&candidate(true)));
    let busy = Offer::of(None, Work::Busy);
    assert!(!busy.skip && !busy.choose);
    assert!(!busy.may_tick(&candidate(false)));
}

mod command_texts {
    use super::commands::{ALLOW_READS, DIAGNOSE, INSTALL, RULES_FILE, SETUP, VERSION};

    const ALL: [&str; 4] = [SETUP, DIAGNOSE, VERSION, ALLOW_READS];

    #[test]
    fn only_the_setup_starts_the_service_and_only_after_the_policy_exists() {
        let mut commands = vec![DIAGNOSE, VERSION, ALLOW_READS];
        commands.extend(INSTALL.iter().map(|(_, c)| *c));
        for command in commands {
            assert!(!command.contains("enable"), "{command}");
            assert!(!command.contains("systemctl start"), "{command}");
        }
        let generate = SETUP.find("usbguard generate-policy").unwrap();
        let start = SETUP
            .find("systemctl enable --now usbguard usbguard-dbus")
            .unwrap();
        assert!(generate < start);
        // the start is chained to the first step: it does not run when that fails
        assert!(SETUP[generate..start].contains("&&"));
    }

    #[test]
    fn the_setup_keeps_an_existing_policy_and_writes_a_private_file() {
        // only a rule line counts as a policy: an empty or comments-only file is replaced
        assert!(SETUP.starts_with("sudo sh -c 'grep -qE \"^[[:space:]]*[^[:space:]#]\" /etc/usbguard/rules.conf 2>/dev/null ||"));
        assert!(SETUP.contains(RULES_FILE));
        // a new file is created with mode 0600
        assert!(SETUP.contains("umask 077"));
    }

    #[test]
    fn nothing_calls_the_bus_name() {
        for command in ALL.into_iter().chain(INSTALL.map(|(_, command)| command)) {
            for word in ["gdbus", "busctl", "dbus-send"] {
                assert!(!command.contains(word), "{word} in {command}");
            }
        }
    }

    #[test]
    fn the_polkit_rule_gives_back_reads_only() {
        for read in ["listRules", "listDevices", "getParameter"] {
            assert!(ALLOW_READS.contains(read));
        }
        for write in [
            "appendRule",
            "removeRule",
            "applyDevicePolicy",
            "setParameter",
        ] {
            assert!(!ALLOW_READS.contains(write));
        }
    }
}

#[test]
fn a_selection_toggles_what_may_be_toggled_and_answers_what_is_chosen() {
    let w = world();
    let found = candidates(&listed(&w.fake), &ids());
    let mut choice = Selection::new(
        found
            .into_iter()
            .map(|c| {
                let chosen = c.checked_by_default();
                (c, chosen)
            })
            .collect(),
    );
    let first = choice.chosen();
    assert_ne!(first.len(), 0);
    let required = choice
        .entries()
        .iter()
        .position(|(c, _)| c.required)
        .unwrap();
    let optional = choice
        .entries()
        .iter()
        .position(|(c, chosen)| !c.required && !chosen)
        .expect("a candidate that starts unchecked");
    // a root hub cannot be unticked, and the choice is as it was
    assert_eq!(choice.set_chosen(required, false), None);
    assert_eq!(choice.chosen(), first);
    // ticking another adds it; ticking it again changes nothing
    let handle = choice.entries()[optional].0.row.handle;
    let after = choice.set_chosen(optional, true).expect("ticked");
    assert!(after.contains(&handle));
    assert_eq!(after.len(), first.len() + 1);
    assert_eq!(choice.set_chosen(optional, true), None);
    // unticking it goes back, and a row that is not there is no change
    assert_eq!(choice.set_chosen(optional, false), Some(first));
    assert_eq!(choice.set_chosen(999, true), None);
}

#[test]
fn the_text_logged_for_a_failure_holds_no_rule_or_serial() {
    let failure = Failure::Rejected {
        rule: "allow id 1234:5678 serial \"SECRET\"".to_owned(),
        reason: "no such parent".to_owned(),
        unfinished: false,
    };
    let raw = failure.raw();
    assert_eq!(raw, "the daemon refused a rule: no such parent");
    assert!(!raw.contains("SECRET"));
    let unreadable = Failure::Daemon {
        error: Error::Unreadable(Box::new(crate::daemon::Unreadable {
            text: "allow serial \"SECRET\"".to_owned(),
            why: "bad".to_owned(),
        })),
        unfinished: false,
    };
    assert!(!unreadable.raw().contains("SECRET"), "{}", unreadable.raw());
}

#[test]
fn an_interrupted_change_is_explained_with_what_is_live_and_each_way_out() {
    use crate::text::pages::{self, guide};

    let left = Interrupted {
        old: 2,
        target: 5,
        live: Live::Mixed,
        restore: Choice {
            prompts: 1,
            lockout: Some(vec!["Keyboard".into()]),
        },
        finish: Choice {
            prompts: 3,
            lockout: None,
        },
    };
    let explained = left.explained();
    assert_eq!(
        explained.live,
        Message::Fixed(pages::Fixed::Guide(guide::Fixed::Mixed))
    );
    assert_eq!(
        explained.restore.line,
        Message::Page(pages::Page::Guide(guide::Page::Restore {
            rules: 2,
            prompts: 1
        }))
    );
    assert_eq!(
        explained.finish.line,
        Message::Page(pages::Page::Guide(guide::Page::Finish {
            rules: 5,
            prompts: 3
        }))
    );
    assert_eq!(explained.restore.warning, Some(Message::LockoutNextRestart));
    assert_eq!(
        explained.finish.warning, None,
        "finishing leaves a keyboard"
    );
    let old = Interrupted {
        live: Live::Old,
        ..left.clone()
    };
    assert_eq!(
        old.explained().live,
        Message::Fixed(pages::Fixed::Guide(guide::Fixed::StillOld))
    );
}
