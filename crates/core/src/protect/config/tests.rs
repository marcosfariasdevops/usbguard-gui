use super::*;
use DeviceTarget::{Allow, Block, Reject};
use InsertedDevicePolicy::{ApplyPolicy, Keep};

fn implicit(target: DeviceTarget) -> Parameter {
    Parameter::ImplicitPolicyTarget(target)
}

fn inserted(policy: InsertedDevicePolicy) -> Parameter {
    Parameter::InsertedDevicePolicy(policy)
}

fn with(implicit: DeviceTarget, inserted: InsertedDevicePolicy) -> Configured {
    Configured { implicit, inserted }
}

#[test]
fn the_values_the_file_sets_are_read_and_the_rest_default() {
    let text = "# comment\nRuleFile=/etc/usbguard/rules.conf\n ImplicitPolicyTarget = reject \nInsertedDevicePolicy=block\n";
    assert_eq!(
        Configured::parse(text),
        Some(with(Reject, InsertedDevicePolicy::Block))
    );
    assert_eq!(Configured::parse(""), Some(Configured::DEFAULT));
    assert_eq!(
        Configured::parse("# ImplicitPolicyTarget=allow\n"),
        Some(Configured::DEFAULT)
    );
}

#[test]
fn a_key_set_twice_takes_its_last_value() {
    let text = "ImplicitPolicyTarget=reject\nImplicitPolicyTarget=block\n";
    assert_eq!(Configured::parse(text).map(|c| c.implicit), Some(Block));
}

#[test]
fn a_value_the_daemon_would_not_accept_is_no_configuration() {
    assert_eq!(Configured::parse("ImplicitPolicyTarget=match\n"), None);
    assert_eq!(Configured::parse("ImplicitPolicyTarget=nope\n"), None);
    assert_eq!(Configured::parse("InsertedDevicePolicy=\n"), None);
}

#[test]
fn an_unreadable_file_counts_as_the_strictest() {
    let missing = Path::new("/nonexistent/usbguard-daemon.conf");
    assert_eq!(Configured::read(missing), Configured::STRICTEST);
}

#[test]
fn implicit_target_may_not_go_looser_than_configured() {
    for (configured, accepted) in [
        (Reject, vec![Reject]),
        (Block, vec![Reject, Block]),
        (Allow, vec![Reject, Block, Allow]),
    ] {
        let config = with(configured, ApplyPolicy);
        for target in [Allow, Block, Reject] {
            assert_eq!(
                config.permits(implicit(target)),
                accepted.contains(&target),
                "configured {configured:?}, requested {target:?}"
            );
        }
    }
}

#[test]
fn inserted_policy_may_not_go_looser_than_configured() {
    use InsertedDevicePolicy::{Block as Lock, Reject as Eject};
    for (configured, accepted) in [
        (Eject, vec![Eject]),
        (Lock, vec![Eject, Lock]),
        (ApplyPolicy, vec![Eject, Lock, ApplyPolicy]),
        (Keep, vec![Eject, Lock, ApplyPolicy, Keep]),
    ] {
        let config = with(Allow, configured);
        for policy in [Eject, Lock, ApplyPolicy, Keep] {
            assert_eq!(
                config.permits(inserted(policy)),
                accepted.contains(&policy),
                "configured {configured:?}, requested {policy:?}"
            );
        }
    }
}

#[test]
fn the_strictest_accepts_only_what_is_already_strictest() {
    assert!(Configured::STRICTEST.permits(implicit(Reject)));
    assert!(!Configured::STRICTEST.permits(implicit(Block)));
    assert!(!Configured::STRICTEST.permits(inserted(InsertedDevicePolicy::Block)));
    assert!(!Configured::STRICTEST.permits(inserted(ApplyPolicy)));
}
