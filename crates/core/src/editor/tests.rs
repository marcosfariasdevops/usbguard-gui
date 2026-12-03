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

    fn apply_preset(
        &self,
        _id: &str,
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
        unreadable: None,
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
        let rows: Vec<Row> = rows(&document, &UsbIds::default())
            .into_iter()
            .map(|(row, _)| row)
            .collect();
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
        tracker.set_active(Some(id.clone()), true);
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
                (None::<&NoHelper>, apply::Via::Rules("Home")),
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

mod disabled {
    use super::*;

    fn set(at: usize, enabled: bool, expected: &str) -> Edit {
        let _ = expected;
        Edit::SetEnabled { at, enabled }
    }

    #[test]
    fn a_rule_turned_off_stays_in_its_place_and_is_not_applied() {
        let dir = TempDir::new();
        let (mut presets, id) = home(
            &dir,
            "# home\nallow id 0001:0001\nallow id 0002:0002\nallow id 0003:0003\n",
        );
        apply_edit(
            &mut presets,
            &request(&id, set(1, false, ""), "allow id 0002:0002"),
            &Surroundings::default(),
        )
        .expect("turned off");
        let preset = presets.get(&id).unwrap();
        assert_eq!(
            texts(&presets, &id),
            ["allow id 0001:0001", "allow id 0003:0003"]
        );
        assert_eq!(preset.disabled_count(), 1);
        assert_eq!(preset.entry_count(), 3);
        let listed = rows(preset.document(), &UsbIds::default());
        assert_eq!(
            listed.iter().map(|(_, off)| *off).collect::<Vec<_>>(),
            [false, true, false]
        );
        // the position and the state survive a restart
        let reopened = dir.presets();
        assert_eq!(
            reopened.get(&id).unwrap().text(),
            "# home\nallow id 0001:0001\n# off: allow id 0002:0002\nallow id 0003:0003\n"
        );
        apply_edit(
            &mut presets,
            &request(&id, set(1, true, ""), "allow id 0002:0002"),
            &Surroundings::default(),
        )
        .expect("turned on");
        assert_eq!(presets.get(&id).unwrap().disabled_count(), 0);
        assert_eq!(texts(&presets, &id).len(), 3);
    }

    #[test]
    fn a_disabled_rule_can_be_moved_retargeted_and_deleted() {
        let dir = TempDir::new();
        let (mut presets, id) = home(&dir, "allow id 0001:0001\n# off: allow id 0002:0002\n");
        let around = Surroundings::default();
        apply_edit(
            &mut presets,
            &request(
                &id,
                Edit::SetTarget {
                    at: 1,
                    target: Target::Block,
                },
                "allow id 0002:0002",
            ),
            &around,
        )
        .expect("retargeted");
        apply_edit(
            &mut presets,
            &request(&id, Edit::MoveUp { at: 1 }, "block id 0002:0002"),
            &around,
        )
        .expect("moved");
        assert_eq!(
            presets.get(&id).unwrap().text(),
            "# off: block id 0002:0002\nallow id 0001:0001\n"
        );
        apply_edit(
            &mut presets,
            &request(&id, Edit::Delete { at: 0 }, "block id 0002:0002"),
            &around,
        )
        .expect("deleted");
        assert_eq!(presets.get(&id).unwrap().disabled_count(), 0);
    }

    #[test]
    fn turning_off_the_only_keyboard_rule_is_guarded_and_a_disabled_one_never_guards() {
        let dir = TempDir::new();
        let (mut presets, id) = home(&dir, &format!("{KEYBOARD_ID}\n"));
        let off = request(&id, set(0, false, ""), KEYBOARD_ID);
        assert!(matches!(
            apply_edit(&mut presets, &off, &computer()),
            Err(EditError::Lockout { .. })
        ));
        assert_eq!(presets.get(&id).unwrap().disabled_count(), 0);
        let mut confirmed = off;
        confirmed.confirmed = true;
        apply_edit(&mut presets, &confirmed, &computer()).expect("confirmed");
        // turned on again, the rule keeps the keyboard working: nothing to warn about
        apply_edit(
            &mut presets,
            &request(&id, set(0, true, ""), KEYBOARD_ID),
            &computer(),
        )
        .expect("on");
    }

    #[test]
    fn only_the_exact_marker_makes_a_disabled_rule() {
        let document =
            parse_text("  # off: allow id 0001:0001\n#off: allow id 0002:0002\n# off:allow id 0003:0003\n# off: nonsense\n# off: allow id 0005:0005\n")
                .expect("text");
        assert_eq!(document.disabled_count(), 1);
        assert_eq!(document.rules().count(), 0);
        assert_eq!(
            document
                .lines
                .iter()
                .filter(|l| matches!(l, Line::Comment(_)))
                .count(),
            4
        );
    }

    #[test]
    fn an_unrelated_edit_leaves_a_marker_like_comment_a_comment() {
        let dir = TempDir::new();
        let (mut presets, id) = home(&dir, "allow id 0001:0001\nallow id 0002:0002\n");
        // as an older file would hold it: the comment is a plain comment line
        let mut document = presets.get(&id).unwrap().document().clone();
        document
            .lines
            .insert(0, Line::Comment("# off: allow id 0009:0009".to_owned()));
        presets.set_document(&id, document).unwrap();
        apply_edit(
            &mut presets,
            &request(&id, Edit::Delete { at: 1 }, "allow id 0002:0002"),
            &Surroundings::default(),
        )
        .expect("deleted");
        assert_eq!(presets.get(&id).unwrap().disabled_count(), 0);
        assert_eq!(dir.presets().get(&id).unwrap().disabled_count(), 0);
    }

    #[test]
    fn an_edit_made_on_a_stale_list_is_refused() {
        let dir = TempDir::new();
        let (mut presets, id) = home(&dir, "allow id 0001:0001\n");
        let result = apply_edit(
            &mut presets,
            &request(&id, set(0, false, ""), "allow id 0009:0009"),
            &Surroundings::default(),
        );
        assert_eq!(result, Err(EditError::Changed));
    }

    #[test]
    fn the_text_view_keeps_disabled_rules_and_reads_them_back() {
        let dir = TempDir::new();
        let (mut presets, id) = home(&dir, "allow id 0001:0001\n# off: allow id 0002:0002\n");
        let shown = presets.get(&id).unwrap().text();
        assert_eq!(shown, "allow id 0001:0001\n# off: allow id 0002:0002\n");
        let edited = parse_text(&format!("{shown}allow id 0003:0003\n")).expect("text");
        apply_edit(
            &mut presets,
            &request(&id, Edit::Text(edited), &shown),
            &Surroundings::default(),
        )
        .expect("saved");
        let preset = presets.get(&id).unwrap();
        assert_eq!(preset.disabled_count(), 1);
        assert_eq!(preset.rule_count(), 2);
    }
}

mod text {
    use super::*;

    /// The text of a preset with a comment, a blank line, and clauses the list does not describe:
    /// a condition, a label and a hash.
    const RICH: &str = "# office\nallow id 0001:0001 label \"desk\" if !rule-applied\n\nblock id 0002:0002 hash \"abc\" # old dock\nallow id 0003:0003\n";

    fn save(presets: &mut Presets, id: &str, text: &str) -> Result<(), EditError> {
        let shown = presets.get(id).expect("preset").text();
        let document = parse_text(text)?;
        apply_edit(
            presets,
            &request(id, Edit::Text(document), &shown),
            &Surroundings::default(),
        )
    }

    /// Saving `text` into a preset of two rules fails with `check` and leaves the file as it was.
    fn refused(text: &str, check: impl FnOnce(EditError)) {
        let dir = TempDir::new();
        let (mut presets, id) = home(&dir, "# two\nallow id 0001:0001\nallow id 0002:0002\n");
        let before = std::fs::read(dir.file(&id)).unwrap();
        check(save(&mut presets, &id, text).expect_err("refused"));
        assert_eq!(std::fs::read(dir.file(&id)).unwrap(), before);
        assert_eq!(
            dir.presets().get(&id).unwrap().text(),
            "# two\nallow id 0001:0001\nallow id 0002:0002\n"
        );
    }

    #[test]
    fn the_whole_text_is_saved_with_its_comments_and_rules_in_canonical_form() {
        let dir = TempDir::new();
        let (mut presets, id) = home(&dir, "allow id 0001:0001\n");
        save(
            &mut presets,
            &id,
            "# office\n\nallow   id 0001:0001   name \"A\"  # first\nblock\n",
        )
        .expect("saved");
        assert_eq!(
            dir.presets().get(&id).unwrap().text(),
            "# office\n\nallow id 0001:0001 name \"A\" # first\nblock\n"
        );
    }

    #[test]
    fn invalid_text_names_the_line_column_and_token_and_is_not_saved() {
        refused(
            "# fine\nallow id 0001:0001\nallow id 0002:0002 nmae \"x\"\n",
            |error| match error {
                EditError::Invalid(error) => {
                    assert_eq!((error.line, error.column), (3, 20));
                    assert_eq!(error.token, "nmae");
                    assert!(
                        EditError::Invalid(error.clone())
                            .detail()
                            .starts_with("line 3, column 20:"),
                        "{error}"
                    );
                }
                other => panic!("expected the parser's error, got {other:?}"),
            },
        );
        refused("allow\nnot a rule\n", |error| {
            assert!(
                matches!(&error, EditError::Invalid(e) if e.line == 2 && e.column == 1 && e.token == "not"),
                "{error:?}"
            );
        });
    }

    #[test]
    fn text_over_the_shared_cap_or_with_a_nul_is_not_saved() {
        refused(&"allow id 0001:0001\n".repeat(SET_MAX_RULES + 1), |error| {
            assert_eq!(error, EditError::TooManyRules);
        });
        refused(&format!("#{}\n", "x".repeat(SET_MAX_BYTES)), |error| {
            assert_eq!(error, EditError::TooLarge);
        });
        refused("allow\n# a\0b\n", |error| assert_eq!(error, EditError::Nul));
    }

    #[test]
    fn text_written_over_a_preset_that_changed_meanwhile_is_not_saved() {
        let dir = TempDir::new();
        let (mut presets, id) = home(&dir, "allow id 0001:0001\n");
        let shown = presets.get(&id).unwrap().text();
        presets
            .set_rules(&id, "allow id 0001:0001\nallow id 0009:0009\n")
            .expect("changed elsewhere");
        let document = parse_text("block\n").expect("valid");
        assert_eq!(
            apply_edit(
                &mut presets,
                &request(&id, Edit::Text(document), &shown),
                &Surroundings::default()
            ),
            Err(EditError::Changed)
        );
        assert_eq!(
            texts(&presets, &id),
            ["allow id 0001:0001", "allow id 0009:0009"]
        );
    }

    #[test]
    fn clauses_the_list_does_not_describe_survive_edits_in_either_view() {
        let dir = TempDir::new();
        let (mut presets, id) = home(&dir, "");
        save(&mut presets, &id, RICH).expect("saved as text");
        assert_eq!(presets.get(&id).unwrap().text(), RICH);

        // the list: the conditional rule is described as such, and edits keep its clauses
        let listed = rows(presets.get(&id).unwrap().document(), &UsbIds::default());
        assert!(listed[0].0.conditional);
        apply_edit(
            &mut presets,
            &request(
                &id,
                Edit::SetTarget {
                    at: 0,
                    target: Target::Block,
                },
                "allow id 0001:0001 label \"desk\" if !rule-applied",
            ),
            &Surroundings::default(),
        )
        .expect("retargeted");
        apply_edit(
            &mut presets,
            &request(
                &id,
                Edit::MoveDown { at: 1 },
                "block id 0002:0002 hash \"abc\" # old dock",
            ),
            &Surroundings::default(),
        )
        .expect("moved");
        let after_list = "# office\nblock id 0001:0001 label \"desk\" if !rule-applied\n\nallow id 0003:0003\nblock id 0002:0002 hash \"abc\" # old dock\n";
        assert_eq!(dir.presets().get(&id).unwrap().text(), after_list);

        // the text again: what the list wrote is what the text view shows, and saving it as it
        // is changes nothing
        save(&mut presets, &id, after_list).expect("saved unchanged");
        assert_eq!(dir.presets().get(&id).unwrap().text(), after_list);
        let edited =
            after_list.replace("hash \"abc\"", "hash \"abc\" with-connect-type \"hotplug\"");
        save(&mut presets, &id, &edited).expect("saved as text");
        apply_edit(
            &mut presets,
            &request(&id, Edit::Delete { at: 1 }, "allow id 0003:0003"),
            &Surroundings::default(),
        )
        .expect("deleted");
        assert_eq!(
            dir.presets().get(&id).unwrap().text(),
            "# office\nblock id 0001:0001 label \"desk\" if !rule-applied\n\nblock id 0002:0002 hash \"abc\" with-connect-type \"hotplug\" # old dock\n"
        );
    }

    #[test]
    fn text_that_would_lock_out_the_keyboard_warns_until_confirmed() {
        let dir = TempDir::new();
        let (mut presets, id) = home(&dir, &format!("{KEYBOARD_ID}\n{STICK_ID}\n"));
        let shown = presets.get(&id).unwrap().text();
        let document = parse_text(&format!("{STICK_ID}\n")).expect("valid");
        let mut ask = request(&id, Edit::Text(document), &shown);
        assert!(matches!(
            apply_edit(&mut presets, &ask, &computer()),
            Err(EditError::Lockout { .. })
        ));
        ask.confirmed = true;
        apply_edit(&mut presets, &ask, &computer()).expect("saved once confirmed");
        assert_eq!(texts(&presets, &id), [STICK_ID]);
    }

    #[test]
    fn saving_the_active_preset_as_text_shows_it_modified() {
        let dir = TempDir::new();
        let (mut presets, id) = home(&dir, "allow id 0001:0001\n");
        let fake =
            FakeDaemon::new().with_rule_file(presets.get(&id).unwrap().rules().cloned().collect());
        let mut tracker = Tracker::new(File::<State>::open(Some(dir.0.join("state.toml"))));
        tracker.set_active(Some(id.clone()), true);
        let live = block_on(fake.list_rule_lines(None)).expect("running");
        tracker.listed(Some(live.clone()), &mut presets);
        assert_eq!(tracker.status(&presets), Status::Active);
        save(
            &mut presets,
            &id,
            "# now with a comment\nallow id 0001:0001\n",
        )
        .expect("saved");
        tracker.listed(Some(live.clone()), &mut presets);
        assert_eq!(
            tracker.status(&presets),
            Status::Active,
            "a comment does not count"
        );
        save(&mut presets, &id, "allow id 0001:0001\nblock\n").expect("saved");
        tracker.listed(Some(live), &mut presets);
        assert_eq!(tracker.status(&presets), Status::Modified);
    }

    #[test]
    fn a_rule_the_daemon_rejects_on_apply_is_named_with_its_reason() {
        let dir = TempDir::new();
        let refused_rule = "block id 0002:0002 if !rule-applied";
        let fake = FakeDaemon::new();
        fake.reject(rule(refused_rule), "Invalid rule");
        let (mut presets, id) = home(&dir, "");
        let store = Store::at(dir.0.join("journal"));
        let apply_it = |presets: &Presets| {
            block_on(active::apply(
                &fake,
                &store,
                0,
                (None::<&NoHelper>, apply::Via::Rules("Home")),
                presets.get(&id).unwrap(),
                false,
            ))
        };

        // the first write: nothing is changed and no journal is left
        save(
            &mut presets,
            &id,
            &format!("{refused_rule}\nallow id 0001:0001\n"),
        )
        .expect("saved");
        let failure = apply_it(&presets).expect_err("rejected");
        assert_eq!(failure.key(), "rejected");
        assert_eq!(failure.rejected_rule(), refused_rule);
        assert_eq!(failure.detail(), "USBGuard refused it");
        assert!(!failure.unfinished());
        assert_eq!(store.read(), Ok(None));
        assert_eq!(block_on(fake.list_rules(None)).unwrap(), []);

        // after another rule went in: the journal is kept for the interrupted-change page
        save(
            &mut presets,
            &id,
            &format!("allow id 0001:0001\n{refused_rule}\n"),
        )
        .expect("saved");
        let failure = apply_it(&presets).expect_err("rejected");
        assert_eq!(failure.key(), "rejected");
        assert_eq!(failure.rejected_rule(), refused_rule);
        assert!(failure.unfinished());
        assert!(store.read().expect("readable").is_some());
    }
}

#[test]
fn a_text_problem_says_where_the_first_bad_line_is() {
    assert_eq!(text_problem("allow\nblock\n"), None);
    let problem = text_problem("allow\nnot a rule\n").expect("a problem");
    assert!(
        matches!(problem.error, EditError::Invalid(_)),
        "{problem:?}"
    );
    assert_eq!(problem.line, 2);
    assert!(problem.column >= 1);
    // an error that is not a place in the text has none
    let nul = text_problem("allow\0").expect("a problem");
    assert_eq!((nul.error, nul.line, nul.column), (EditError::Nul, 0, 0));
}

#[test]
fn a_typed_rule_has_a_problem_until_it_decides() {
    assert_eq!(rule_problem("allow"), None);
    assert_eq!(rule_problem("  "), Some(EditError::Empty));
    assert_eq!(rule_problem("allow\nblock"), Some(EditError::NotOneRule));
    assert_eq!(rule_problem("match"), Some(EditError::NotDeciding));
}

#[test]
fn a_list_is_split_at_commas_without_empty_items() {
    assert_eq!(split_list("1-1, 1-2,,  ,3"), ["1-1", "1-2", "3"]);
    assert_eq!(split_list(""), Vec::<String>::new());
}

#[test]
fn an_edit_is_made_from_a_keyword_and_a_direction() {
    assert_eq!(
        Edit::target_by_keyword(3, "block"),
        Edit::SetTarget {
            at: 3,
            target: Target::Block
        }
    );
    assert_eq!(
        Edit::target_by_keyword(3, "nonsense"),
        Edit::SetTarget {
            at: 3,
            target: Target::Match
        }
    );
    assert_eq!(Edit::moved(1, true), Edit::MoveUp { at: 1 });
    assert_eq!(Edit::moved(1, false), Edit::MoveDown { at: 1 });
}
