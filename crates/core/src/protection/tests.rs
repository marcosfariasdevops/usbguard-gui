use super::*;

const BASE: Values = Values::DEFAULT;

fn values(inserted: InsertedDevicePolicy, implicit: DeviceTarget) -> Values {
    Values { inserted, implicit }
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
        assert_eq!(state.key(), format!("{wanted:?}").to_lowercase());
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
