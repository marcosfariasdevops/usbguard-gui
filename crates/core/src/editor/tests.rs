use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use futures_executor::block_on;

use super::*;
use crate::active::{self, Status, Tracker};
use crate::apply::{self, ApplyError, Outcome, Store};
use crate::daemon::{FakeDaemon, PluggedDevice};
use crate::guard::Certainty;
use crate::rule::{SET_MAX_BYTES, SET_MAX_RULES};
use crate::store::{File, State};

/// A directory that goes away with the test.
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "usbguard-gui-editor-{}-{}",
            std::process::id(),
            COUNT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        Self(dir)
    }

    fn presets(&self) -> Presets {
        Presets::open(Some(self.0.join("presets")))
    }

    fn file(&self, id: &str) -> PathBuf {
        self.0.join("presets").join(format!("{id}.toml"))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Never called: these tests apply without the helper.
struct NoHelper;

impl apply::Helper for NoHelper {
    fn apply_rules(
        &self,
        _label: &str,
        _expected: &[Rule],
        _target: &[Rule],
        _options: apply::Options,
    ) -> impl std::future::Future<Output = Result<Outcome, ApplyError>> {
        std::future::ready(Err(ApplyError::Pending))
    }
}

fn rule(text: &str) -> Rule {
    parse_rule(text).unwrap_or_else(|e| panic!("{text}: {e}"))
}

fn device(handle: u32, text: &str) -> Device {
    Device {
        handle: DeviceHandle(handle),
        target: DeviceTarget::Allow,
        rule: rule(text),
    }
}

const KEYBOARD_ID: &str = "allow id 046d:c31c";
const STICK_ID: &str = "allow id 0781:5581";

fn keyboard() -> Device {
    device(
        1,
        "allow id 046d:c31c serial \"K1\" name \"Keyboard\" hash \"kb\" parent-hash \"root\" via-port \"1-1\" with-interface 03:01:01 with-connect-type \"hotplug\"",
    )
}

fn stick() -> Device {
    device(
        2,
        "allow id 0781:5581 name \"Stick\" hash \"st\" parent-hash \"root\" via-port \"1-3\" with-interface 08:06:50 with-connect-type \"hotplug\"",
    )
}

/// A keyboard and a flash drive are connected, both allowed, and nothing else is an input.
fn computer() -> Surroundings {
    Surroundings {
        devices: vec![keyboard(), stick()],
        implicit: DeviceTarget::Block,
        other_inputs: 0,
    }
}

/// The preset's rules as text, one per line.
fn texts(presets: &Presets, id: &str) -> Vec<String> {
    presets
        .get(id)
        .expect("preset")
        .rules()
        .map(ToString::to_string)
        .collect()
}

fn request(id: &str, edit: Edit, expected: &str) -> Request {
    Request {
        preset: id.to_owned(),
        edit,
        expected: expected.to_owned(),
        confirmed: false,
    }
}

/// A preset named "Home" with these lines.
fn home(dir: &TempDir, text: &str) -> (Presets, String) {
    let mut presets = dir.presets();
    let id = presets.create("Home", text).expect("created");
    (presets, id)
}

mod editing {
    use super::*;

    #[test]
    fn moving_swaps_two_rules_and_leaves_comments_in_place() {
        let dir = TempDir::new();
        let (mut presets, id) = home(
            &dir,
            "# home\nallow id 0001:0001\n\nallow id 0002:0002 # second\nallow id 0003:0003\n",
        );
        apply_edit(
            &mut presets,
            &request(&id, Edit::MoveUp { at: 1 }, "allow id 0002:0002 # second"),
            &Surroundings::default(),
        )
        .expect("moved");
        assert_eq!(
            presets.get(&id).unwrap().text(),
            "# home\nallow id 0002:0002 # second\n\nallow id 0001:0001\nallow id 0003:0003\n"
        );
        apply_edit(
            &mut presets,
            &request(&id, Edit::MoveDown { at: 1 }, "allow id 0001:0001"),
            &Surroundings::default(),
        )
        .expect("moved");
        assert_eq!(
            texts(&presets, &id),
            [
                "allow id 0002:0002 # second",
                "allow id 0003:0003",
                "allow id 0001:0001"
            ]
        );
    }

    #[test]
    fn a_new_target_keeps_the_match_and_delete_removes_one_rule() {
        let dir = TempDir::new();
        let (mut presets, id) = home(
            &dir,
            "allow id 0001:0001 via-port \"1-2\"\nallow id 0002:0002\n",
        );
        apply_edit(
            &mut presets,
            &request(
                &id,
                Edit::SetTarget {
                    at: 0,
                    target: Target::Reject,
                },
                "allow id 0001:0001 via-port \"1-2\"",
            ),
            &Surroundings::default(),
        )
        .expect("changed");
        apply_edit(
            &mut presets,
            &request(&id, Edit::Delete { at: 1 }, "allow id 0002:0002"),
            &Surroundings::default(),
        )
        .expect("deleted");
        assert_eq!(
            texts(&presets, &id),
            ["reject id 0001:0001 via-port \"1-2\""]
        );
    }

    #[test]
    fn a_typed_rule_is_added_last_in_canonical_form_and_saved() {
        let dir = TempDir::new();
        let (mut presets, id) = home(&dir, "");
        let typed = parse_one("  block   id 1234:5678   name \"Pad\"\n").expect("a rule");
        apply_edit(
            &mut presets,
            &request(&id, Edit::Add(typed), ""),
            &Surroundings::default(),
        )
        .expect("added");
        let reread = dir.presets();
        assert_eq!(
            reread.get(&id).unwrap().text(),
            "block id 1234:5678 name \"Pad\"\n"
        );
    }

    #[test]
    fn a_rule_from_a_device_is_the_one_allow_always_writes() {
        let devices = [keyboard(), stick()];
        let any_port = rule_for_device(&devices, DeviceHandle(2), false).expect("connected");
        assert_eq!(
            any_port.to_string(),
            "allow id 0781:5581 name \"Stick\" hash \"st\" with-interface 08:06:50 with-connect-type \"hotplug\""
        );
        let this_port = rule_for_device(&devices, DeviceHandle(2), true).expect("connected");
        assert!(this_port.to_string().contains("via-port \"1-3\""));
        assert_eq!(
            rule_for_device(&devices, DeviceHandle(9), false),
            Err(EditError::Gone)
        );
    }

    #[test]
    fn rows_describe_each_rule_in_plain_terms_in_order() {
        let document = Document::parse(
            "# kept\nblock id 0781:5581 via-port \"1-3\"\nallow with-interface 03:01:01\n",
        );
        let rows = rows(&document, &UsbIds::default());
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].id, RuleId(0));
        assert_eq!(rows[0].target_key(), "block");
        assert_eq!(rows[0].device_id, "0781:5581");
        assert_eq!(rows[0].port, "1-3");
        assert_eq!(rows[1].target_key(), "allow");
        assert_eq!(rows[1].kinds.first().map(|k| k.key()), Some("keyboard"));
    }

    #[test]
    fn editing_the_active_preset_shows_it_modified_and_writes_nothing_to_usbguard() {
        let dir = TempDir::new();
        let (mut presets, id) = home(&dir, "allow id 0001:0001\nallow id 0002:0002\n");
        let fake =
            FakeDaemon::new().with_rule_file(presets.get(&id).unwrap().rules().cloned().collect());
        let mut tracker = Tracker::new(File::<State>::open(Some(dir.0.join("state.toml"))));
        tracker.applied::<()>(&id, &Ok(())).expect("noted");
        let live = block_on(fake.list_rule_lines(None)).expect("running");
        tracker.listed(Some(live.clone()), &mut presets);
        assert_eq!(tracker.status(&presets), Status::Active);
        let saves = fake.save_count();
        apply_edit(
            &mut presets,
            &request(&id, Edit::MoveDown { at: 0 }, "allow id 0001:0001"),
            &Surroundings::default(),
        )
        .expect("moved");
        tracker.listed(Some(live), &mut presets);
        assert_eq!(tracker.status(&presets), Status::Modified);
        assert_eq!(fake.save_count(), saves);
    }
}

mod applied {
    use super::*;

    fn live(fake: &FakeDaemon) -> Vec<String> {
        block_on(fake.list_rules(None))
            .expect("running")
            .iter()
            .map(|r| r.rule.to_string())
            .collect()
    }

    #[test]
    fn a_reordered_preset_applies_in_its_new_order() {
        let dir = TempDir::new();
        let fake = FakeDaemon::new();
        let _ = fake.plug(PluggedDevice::new(0x046d, 0xc31c, "Keyboard"));
        let (mut presets, id) = home(
            &dir,
            &format!("{KEYBOARD_ID}\n{STICK_ID}\nblock id 0781:*\n"),
        );
        let store = Store::at(dir.0.join("journal"));
        let apply_it = |presets: &Presets| {
            block_on(active::apply(
                &fake,
                &store,
                0,
                (None::<&NoHelper>, "Home"),
                presets.get(&id).unwrap(),
                false,
            ))
            .expect("applied")
        };
        apply_it(&presets);
        assert_eq!(live(&fake), [KEYBOARD_ID, STICK_ID, "block id 0781:*"]);

        let around = block_on(Surroundings::read(&fake, 0)).expect("read");
        apply_edit(
            &mut presets,
            &request(&id, Edit::MoveUp { at: 2 }, "block id 0781:*"),
            &around,
        )
        .expect("moved");
        apply_it(&presets);
        assert_eq!(live(&fake), [KEYBOARD_ID, "block id 0781:*", STICK_ID]);

        apply_edit(
            &mut presets,
            &request(&id, Edit::MoveUp { at: 1 }, "block id 0781:*"),
            &around,
        )
        .expect("moved");
        apply_it(&presets);
        assert_eq!(live(&fake), ["block id 0781:*", KEYBOARD_ID, STICK_ID]);
    }
}

mod refused {
    use super::*;

    /// Makes `edit` on a preset of two rules, which must fail with `error` and leave the file as it
    /// was.
    fn refused(edit: Edit, expected: &str, error: &EditError) {
        let dir = TempDir::new();
        let (mut presets, id) = home(&dir, "# two\nallow id 0001:0001\nallow id 0002:0002\n");
        let before = std::fs::read(dir.file(&id)).unwrap();
        assert_eq!(
            apply_edit(
                &mut presets,
                &request(&id, edit, expected),
                &Surroundings::default()
            )
            .as_ref(),
            Err(error)
        );
        assert_eq!(std::fs::read(dir.file(&id)).unwrap(), before);
        assert_eq!(
            texts(&presets, &id),
            ["allow id 0001:0001", "allow id 0002:0002"]
        );
    }

    #[test]
    fn a_rule_that_is_not_the_one_the_list_showed() {
        refused(
            Edit::Delete { at: 0 },
            "allow id 0002:0002",
            &EditError::Changed,
        );
        refused(
            Edit::Delete { at: 2 },
            "allow id 0002:0002",
            &EditError::Changed,
        );
    }

    #[test]
    fn moving_past_either_end() {
        refused(
            Edit::MoveUp { at: 0 },
            "allow id 0001:0001",
            &EditError::AtEdge,
        );
        refused(
            Edit::MoveDown { at: 1 },
            "allow id 0002:0002",
            &EditError::AtEdge,
        );
    }

    #[test]
    fn a_target_that_decides_nothing() {
        refused(
            Edit::SetTarget {
                at: 0,
                target: Target::Match,
            },
            "allow id 0001:0001",
            &EditError::NotDeciding,
        );
        refused(
            Edit::Add(rule("match id 0003:0003")),
            "",
            &EditError::NotDeciding,
        );
    }

    #[test]
    fn a_preset_that_is_gone() {
        let dir = TempDir::new();
        let mut presets = dir.presets();
        assert_eq!(
            apply_edit(
                &mut presets,
                &request("nope", Edit::Delete { at: 0 }, "allow"),
                &Surroundings::default()
            ),
            Err(EditError::NotFound)
        );
    }

    #[test]
    fn typed_text_that_is_not_one_deciding_rule() {
        assert_eq!(parse_one(" \n "), Err(EditError::Empty));
        assert_eq!(
            parse_one("allow id 0001:0001\nallow id 0002:0002"),
            Err(EditError::NotOneRule)
        );
        assert!(matches!(
            parse_one("allow id nonsense"),
            Err(EditError::Invalid(_))
        ));
        assert_eq!(
            parse_one("device id 0001:0001"),
            Err(EditError::NotDeciding)
        );
        assert_eq!(
            parse_one("allow").map(|r| r.to_string()),
            Ok("allow".to_owned())
        );
    }

    #[test]
    fn a_rule_over_the_rule_count_cap() {
        let dir = TempDir::new();
        let full = "allow id 0001:0001\n".repeat(SET_MAX_RULES);
        let (mut presets, id) = home(&dir, &full);
        assert_eq!(
            apply_edit(
                &mut presets,
                &request(&id, Edit::Add(rule("allow")), ""),
                &Surroundings::default()
            ),
            Err(EditError::TooManyRules)
        );
        assert_eq!(presets.get(&id).unwrap().rule_count(), SET_MAX_RULES);
    }

    #[test]
    fn a_rule_over_the_size_cap() {
        let dir = TempDir::new();
        let big = format!("#{}\n", "x".repeat(SET_MAX_BYTES - 4));
        let (mut presets, id) = home(&dir, &big);
        assert_eq!(
            apply_edit(
                &mut presets,
                &request(&id, Edit::Add(rule("allow id 0001:0001")), ""),
                &Surroundings::default()
            ),
            Err(EditError::TooLarge)
        );
        assert_eq!(presets.get(&id).unwrap().rule_count(), 0);
    }
}

mod guarded {
    use super::*;

    /// A preset that allows the keyboard and the flash drive, then blocks the rest of the flash
    /// drive's vendor.
    const HOME: [&str; 3] = [KEYBOARD_ID, STICK_ID, "block id 0781:*"];

    fn edit_home(edit: Edit, expected: &str, around: &Surroundings) -> Result<(), EditError> {
        let dir = TempDir::new();
        let (mut presets, id) = home(&dir, &HOME.join("\n"));
        let result = apply_edit(&mut presets, &request(&id, edit.clone(), expected), around);
        if result.is_err() {
            assert_eq!(texts(&presets, &id), HOME, "nothing is saved");
            let mut confirmed = request(&id, edit, expected);
            confirmed.confirmed = true;
            apply_edit(&mut presets, &confirmed, around).expect("saved once confirmed");
            assert_ne!(texts(&presets, &id), HOME);
        }
        result
    }

    fn warns(result: Result<(), EditError>) -> Vec<String> {
        match result {
            Err(EditError::Lockout { lockout, names }) => {
                assert_eq!(lockout.certainty, Certainty::Certain);
                assert_eq!(lockout.devices.len(), 1);
                names
            }
            other => panic!("expected a lock-out warning, got {other:?}"),
        }
    }

    #[test]
    fn deleting_the_keyboards_rule_warns_and_another_does_not() {
        let names = warns(edit_home(Edit::Delete { at: 0 }, KEYBOARD_ID, &computer()));
        assert_eq!(names, ["Keyboard"]);
        assert_eq!(
            edit_home(Edit::Delete { at: 1 }, STICK_ID, &computer()),
            Ok(())
        );
    }

    #[test]
    fn moving_a_block_rule_in_front_of_the_keyboard_warns_and_other_moves_do_not() {
        let dir = TempDir::new();
        let (mut presets, id) = home(&dir, &format!("{KEYBOARD_ID}\nblock id 046d:*\n"));
        let result = apply_edit(
            &mut presets,
            &request(&id, Edit::MoveUp { at: 1 }, "block id 046d:*"),
            &computer(),
        );
        assert_eq!(warns(result), ["Keyboard"]);
        assert_eq!(
            edit_home(Edit::MoveUp { at: 2 }, "block id 0781:*", &computer()),
            Ok(()),
            "the flash drive is not an input device"
        );
        assert_eq!(
            edit_home(Edit::MoveDown { at: 0 }, KEYBOARD_ID, &computer()),
            Ok(())
        );
    }

    #[test]
    fn blocking_the_keyboard_warns_and_blocking_the_flash_drive_does_not() {
        for target in [Target::Block, Target::Reject] {
            warns(edit_home(
                Edit::SetTarget { at: 0, target },
                KEYBOARD_ID,
                &computer(),
            ));
        }
        assert_eq!(
            edit_home(
                Edit::SetTarget {
                    at: 1,
                    target: Target::Block
                },
                STICK_ID,
                &computer()
            ),
            Ok(())
        );
    }

    #[test]
    fn another_keyboard_outside_usbguard_or_no_connected_device_means_no_warning() {
        let with_laptop_keyboard = Surroundings {
            other_inputs: 1,
            ..computer()
        };
        assert_eq!(
            edit_home(Edit::Delete { at: 0 }, KEYBOARD_ID, &with_laptop_keyboard),
            Ok(())
        );
        assert_eq!(
            edit_home(
                Edit::Delete { at: 0 },
                KEYBOARD_ID,
                &Surroundings::default()
            ),
            Ok(())
        );
    }

    #[test]
    fn an_edit_that_does_not_change_an_existing_lock_out_does_not_warn() {
        let dir = TempDir::new();
        let (mut presets, id) = home(&dir, &format!("{STICK_ID}\nallow id 0001:0001\n"));
        assert_eq!(
            apply_edit(
                &mut presets,
                &request(&id, Edit::Delete { at: 1 }, "allow id 0001:0001"),
                &computer()
            ),
            Ok(())
        );
    }

    #[test]
    fn while_paused_the_default_for_unknown_devices_is_taken_as_block() {
        let fake = FakeDaemon::new();
        let _ = fake.plug(PluggedDevice::new(0x046d, 0xc31c, "Keyboard"));
        block_on(fake.set_parameter(Parameter::ImplicitPolicyTarget(DeviceTarget::Allow)))
            .expect("paused");
        let around = block_on(Surroundings::read(&fake, 0)).expect("read");
        assert_eq!(around.implicit, DeviceTarget::Block);
        assert_eq!(around.devices.len(), 1);
    }
}
