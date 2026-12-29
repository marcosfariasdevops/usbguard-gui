use super::*;

const BASE: Values = Values::DEFAULT;

fn values(inserted: InsertedDevicePolicy, implicit: DeviceTarget) -> Values {
    Values { inserted, implicit }
}

/// Protected is the baseline: where the baseline allows unknown devices, no request reaches it.
#[test]
fn protected_is_reachable_only_from_a_guarded_baseline() {
    use DeviceTarget::Allow;
    use InsertedDevicePolicy::Keep;
    // Custom from a drifted guarded baseline: Protected is the way back
    let drifted = values(Keep, Allow);
    assert_eq!(Protection::of(drifted, BASE), Protection::Custom);
    assert!(Protection::baseline_guarded(BASE));
    assert_eq!(steps(drifted, BASE, Wanted::Protected).len(), 2);
    // Custom from a baseline that allows unknown devices: Protected changes nothing
    let open = values(InsertedDevicePolicy::ApplyPolicy, Allow);
    assert_eq!(Protection::of(open, open), Protection::Custom);
    assert!(!Protection::baseline_guarded(open));
    assert_eq!(steps(open, open, Wanted::Protected).len(), 0);
}

#[test]
fn every_state_is_derived_from_the_two_parameters() {
    use DeviceTarget::{Allow, Block, Reject};
    use InsertedDevicePolicy::{ApplyPolicy, Keep};
    assert_eq!(Protection::of(BASE, BASE), Protection::Protected);
    assert_eq!(
        Protection::of(values(InsertedDevicePolicy::Block, Block), BASE),
        Protection::Locked
    );
    assert_eq!(
        Protection::of(values(ApplyPolicy, Allow), BASE),
        Protection::Paused
    );
    // both at once, or anything else, is not one of the three
    assert_eq!(
        Protection::of(values(InsertedDevicePolicy::Block, Allow), BASE),
        Protection::Custom
    );
    assert_eq!(
        Protection::of(values(Keep, Block), BASE),
        Protection::Custom
    );
    assert_eq!(
        Protection::of(values(ApplyPolicy, Reject), BASE),
        Protection::Custom
    );
}

#[test]
fn a_baseline_that_lets_unknown_devices_in_is_never_protected() {
    let open = values(InsertedDevicePolicy::ApplyPolicy, DeviceTarget::Allow);
    assert_eq!(Protection::of(open, open), Protection::Custom);
    let locked = values(InsertedDevicePolicy::Block, DeviceTarget::Allow);
    assert_eq!(Protection::of(locked, open), Protection::Custom);
}

#[test]
fn protected_is_the_baseline_whatever_it_is() {
    let strict = values(InsertedDevicePolicy::Reject, DeviceTarget::Reject);
    assert_eq!(Protection::of(strict, strict), Protection::Protected);
    let paused = values(InsertedDevicePolicy::Reject, DeviceTarget::Allow);
    assert_eq!(Protection::of(paused, strict), Protection::Paused);
}

#[test]
fn each_wanted_state_derives_back() {
    for wanted in [Wanted::Protected, Wanted::Locked, Wanted::Paused] {
        let reached = wanted.values(BASE);
        let state = Protection::of(reached, BASE);
        assert_eq!(format!("{state:?}"), format!("{wanted:?}"));
    }
}

#[test]
fn steps_tighten_first_and_loosen_last() {
    let paused = Wanted::Paused.values(BASE);
    let locked = Wanted::Locked.values(BASE);
    assert_eq!(
        steps(paused, BASE, Wanted::Locked),
        vec![
            Parameter::ImplicitPolicyTarget(DeviceTarget::Block),
            Parameter::InsertedDevicePolicy(InsertedDevicePolicy::Block),
        ]
    );
    assert_eq!(
        steps(locked, BASE, Wanted::Paused),
        vec![
            Parameter::InsertedDevicePolicy(InsertedDevicePolicy::ApplyPolicy),
            Parameter::ImplicitPolicyTarget(DeviceTarget::Allow),
        ]
    );
    assert_eq!(
        steps(locked, BASE, Wanted::Protected),
        vec![Parameter::InsertedDevicePolicy(
            InsertedDevicePolicy::ApplyPolicy
        )]
    );
    assert_eq!(steps(BASE, BASE, Wanted::Protected), Vec::new());
}

#[test]
fn applying_the_steps_reaches_the_state() {
    let starts = [
        BASE,
        Wanted::Locked.values(BASE),
        Wanted::Paused.values(BASE),
        values(InsertedDevicePolicy::Block, DeviceTarget::Allow),
    ];
    for start in starts {
        for wanted in [Wanted::Protected, Wanted::Locked, Wanted::Paused] {
            let end = steps(start, BASE, wanted)
                .into_iter()
                .fold(start, Values::with);
            assert_eq!(end, wanted.values(BASE), "{start:?} to {wanted:?}");
        }
    }
}

mod hold {
    use super::*;
    use crate::protection::{baseline_after_restart, held_values, hold_for, values_of};

    const NOW: u64 = 1_800_000_000;

    #[test]
    fn a_hold_goes_back_to_the_values_it_names_and_never_to_loose_ones() {
        assert_eq!(values_of(&hold_for(BASE, None, false)), Some(BASE));
        let mut loose = hold_for(BASE, None, false);
        loose.implicit = "allow".to_owned();
        assert_eq!(values_of(&loose), None);
        loose.implicit = "sideways".to_owned();
        assert_eq!(values_of(&loose), None);
    }

    #[test]
    fn a_hold_is_kept_across_a_new_owner_only_while_the_daemon_has_its_values() {
        let paused = hold_for(BASE, Some(NOW + 600), false);
        let paused_values = Wanted::Paused.values(BASE);
        assert_eq!(held_values(&paused), Some(paused_values));
        // only the bridge restarted: the daemon is still Paused
        assert_eq!(baseline_after_restart(Some(&paused), paused_values), BASE);
        let screen = hold_for(BASE, None, true);
        let locked_values = Wanted::Locked.values(BASE);
        assert_eq!(baseline_after_restart(Some(&screen), locked_values), BASE);
        // the daemon restarted with its configuration, whatever that is
        let configured = Values {
            implicit: DeviceTarget::Reject,
            ..BASE
        };
        assert_eq!(
            baseline_after_restart(Some(&paused), configured),
            configured
        );
        assert_eq!(
            baseline_after_restart(Some(&screen), paused_values),
            paused_values
        );
        assert_eq!(baseline_after_restart(None, paused_values), paused_values);
    }
}

/// A pause length that cannot be read is the default; the rest goes on to the Keeper as asked.
#[test]
fn an_unreadable_pause_length_is_the_default() {
    assert_eq!(pause_minutes(-1), PAUSE_DEFAULT);
    assert_eq!(pause_minutes(60), 60);
    assert_eq!(pause_minutes(7), 7);
}

/// Only the outcomes that ask or fail carry names or the system's words.
#[test]
fn an_outcome_hands_over_its_names_and_detail() {
    let asks = Outcome::NeedsConfirmation {
        lockout: Lockout {
            certainty: guard::Certainty::Certain,
            when: guard::When::Now,
            devices: Vec::new(),
        },
        names: vec!["Keyboard".to_owned()],
    };
    assert_eq!(asks.names(), ["Keyboard"]);
    let failed = Outcome::Failed(Error::NotAuthorized);
    assert_eq!(failed.names(), [] as [String; 0]);
    assert_eq!(Outcome::Done.names(), [] as [String; 0]);
}

#[test]
fn paused_offers_each_of_its_lengths_with_its_own_words_and_the_default_chosen_at_first() {
    let choices: Vec<PauseChoice> = pause_choices().collect();
    assert_eq!(
        choices
            .iter()
            .map(|choice| choice.minutes)
            .collect::<Vec<_>>(),
        [5, 15, 60, PAUSE_UNTIL_LOGOUT]
    );
    let chosen: Vec<u64> = choices
        .iter()
        .filter(|choice| choice.default)
        .map(|choice| choice.minutes)
        .collect();
    assert_eq!(chosen, [PAUSE_DEFAULT]);
    // the words go by the length, never by the place in the list
    for choice in &choices {
        assert_eq!(
            choice.words(),
            crate::text::Message::PauseLength {
                minutes: choice.minutes
            }
        );
    }
    let mut said: Vec<String> = choices
        .iter()
        .map(|choice| crate::text::Text::english().show(&choice.words()).text)
        .collect();
    said.sort();
    said.dedup();
    assert_eq!(said.len(), choices.len(), "{said:?}");
}
