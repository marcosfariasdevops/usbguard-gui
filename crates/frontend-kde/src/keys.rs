//! The keys the QML matches: the session and core hand out enums, the QML has no Rust enum to match, so the bridges
//! turn each into a stable name here, at the frontend's edge, and read the names the pages send back. No key is
//! shown to the user.

use usbguard_gui_core::editor::{Action, split_list};
use usbguard_gui_core::policy::Scope;
use usbguard_gui_core::ports::templates::{Choice, Kind};
use usbguard_gui_core::ports::{Plugged, Status};
use usbguard_gui_session::{Answer, DeviceHandle, DeviceTarget, Problem};

/// How a request ended: `done`, the name the request's signal gives to having gone through (`ok`, `done` or
/// empty), or the name of its problem.
pub const fn answer(answer: &Answer, done: &'static str) -> &'static str {
    match answer.problem {
        None => done,
        Some(problem) => self::problem(problem),
    }
}

pub const fn problem(problem: Problem) -> &'static str {
    match problem {
        Problem::NotEmpty => "notEmpty",
        Problem::NothingChosen => "nothingChosen",
        Problem::Lockout => "lockout",
        Problem::Pending => "pending",
        Problem::Journal => "journal",
        Problem::Denied => "denied",
        Problem::NotRunning => "notRunning",
        Problem::NoHelper => "noHelper",
        Problem::Error => "error",
        Problem::Rejected => "rejected",
        Problem::NotFound => "notFound",
        Problem::Unparsed => "unparsed",
        Problem::Paused => "paused",
        Problem::NotSaved => "notSaved",
        Problem::EmptyName => "emptyName",
        Problem::InvalidName => "invalidName",
        Problem::NameTaken => "nameTaken",
        Problem::Unwritable => "unwritable",
        Problem::UnsafeStore => "unsafeStore",
        Problem::InvalidId => "invalidId",
        Problem::Damaged => "damaged",
        Problem::NameDiffers => "nameDiffers",
        Problem::Full => "full",
        Problem::InvalidRules => "invalidRules",
        Problem::Changed => "changed",
        Problem::Unreadable => "unreadable",
        Problem::NotRegular => "notRegular",
        Problem::TooLarge => "tooLarge",
        Problem::TooManyRules => "tooManyRules",
        Problem::NotUtf8 => "notUtf8",
        Problem::Nul => "nul",
        Problem::InvalidRule => "invalidRule",
        Problem::Preset => "preset",
        Problem::AtEdge => "atEdge",
        Problem::Empty => "empty",
        Problem::NotOneRule => "notOneRule",
        Problem::NotDeciding => "notDeciding",
        Problem::Gone => "gone",
    }
}

/// Whether the answer the page got as `key` is a warning the user can put right, and not an error of the system.
pub fn warns(key: &str) -> bool {
    Problem::WARNINGS
        .into_iter()
        .any(|warning| problem(warning) == key)
}

/// What an edit of a preset's rules was, as the `edited` signal names it.
pub const fn action(action: Action) -> &'static str {
    match action {
        Action::Add => "add",
        Action::Target => "target",
        Action::Enabled => "enabled",
        Action::Delete => "delete",
        Action::MoveUp => "moveUp",
        Action::MoveDown => "moveDown",
        Action::Text => "text",
        Action::PortTemplate => "portTemplate",
    }
}

/// The edit the rules page waits to send, by the page's name for it (`target`, `enabled`, `delete`, `moveUp`,
/// `moveDown`, and `addRule` or `addDevice`, which add a rule, as does any other name).
pub fn pending_action(key: &str) -> Action {
    match key {
        "target" => Action::Target,
        "enabled" => Action::Enabled,
        "delete" => Action::Delete,
        "moveUp" => Action::MoveUp,
        "moveDown" => Action::MoveDown,
        _ => Action::Add,
    }
}

/// What the Ports page chose for a port: `block`, `devices` (the connected devices `handles`, between commas; a
/// handle that is no number is left out), `kind:<key>` ([`Kind::key`]), `regenerate` or `remove`. `None` for any
/// other name.
pub fn template_choice(key: &str, handles: &str) -> Option<Choice> {
    match key {
        "block" => Some(Choice::Block),
        "devices" => Some(Choice::Devices(
            split_list(handles)
                .iter()
                .filter_map(|handle| handle.parse().ok().map(DeviceHandle))
                .collect(),
        )),
        "regenerate" => Some(Choice::Regenerate),
        "remove" => Some(Choice::Remove),
        kind => kind
            .strip_prefix("kind:")
            .and_then(Kind::from_key)
            .map(Choice::Kind),
    }
}

/// Whether what is in a port is allowed, taken together.
pub const fn status(status: Status) -> &'static str {
    match status {
        Status::Empty => "empty",
        Status::Allowed => "allowed",
        Status::Blocked => "blocked",
        Status::Unknown => "unknown",
    }
}

/// What the daemon does with a device.
pub const fn device_state(state: DeviceTarget) -> &'static str {
    match state {
        DeviceTarget::Allow => "allowed",
        DeviceTarget::Block => "blocked",
        DeviceTarget::Reject => "rejected",
    }
}

/// What the daemon does with a device in a port; `unknown` for one it does not list.
pub const fn plugged(device: &Plugged) -> &'static str {
    match device.state {
        Some(state) => device_state(state),
        None => "unknown",
    }
}

/// How wide Allow always is for a device.
pub const fn scope(scope: Scope) -> &'static str {
    match scope {
        Scope::ThisUnit => "thisUnit",
        Scope::ThisPort => "thisPort",
        Scope::AnyOfModel => "anyOfModel",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_is_named_by_its_problem_or_as_its_signal_names_done() {
        assert_eq!(answer(&Answer::done(None), "ok"), "ok");
        assert_eq!(answer(&Answer::done(None), ""), "");
        assert_eq!(
            answer(&Answer::failed(Problem::Lockout, None), "done"),
            "lockout"
        );
    }

    /// The logs name a failure as the QML does: core's name for an error is the key of its problem.
    #[test]
    fn a_problem_has_the_name_core_gives_its_error() {
        use usbguard_gui_core::active::Failure as ApplyFailure;
        use usbguard_gui_core::editor::EditError;
        use usbguard_gui_core::first_run::Failure;
        use usbguard_gui_core::guard::{Certainty, Lockout, When};
        use usbguard_gui_core::presets::{Error, ImportError, NameProblem};
        use usbguard_gui_core::rule::parse_rule;
        use usbguard_gui_session::Error as DaemonError;

        let unparsed = || parse_rule("no rule").expect_err("not a rule");
        for error in [
            EditError::NotFound,
            EditError::Changed,
            EditError::AtEdge,
            EditError::Empty,
            EditError::NotOneRule,
            EditError::Invalid(unparsed()),
            EditError::Nul,
            EditError::NotDeciding,
            EditError::Gone,
            EditError::TooLarge,
            EditError::TooManyRules,
            EditError::Lockout {
                lockout: Lockout {
                    certainty: Certainty::Certain,
                    when: When::Now,
                    devices: Vec::new(),
                },
                names: Vec::new(),
            },
            EditError::Unwritable(String::new()),
        ] {
            assert_eq!(problem((&error).into()), error.key(), "{error:?}");
        }
        let library = [
            Error::Name(NameProblem::Empty),
            Error::Name(NameProblem::Invalid),
            Error::Name(NameProblem::Taken),
            Error::NotFound,
            Error::Unwritable(String::new()),
            Error::Unparsed(1),
        ];
        for error in &library {
            assert_eq!(problem(error.into()), error.key(), "{error:?}");
        }
        for error in [
            ImportError::Unreadable(String::new()),
            ImportError::NotRegular,
            ImportError::TooLarge,
            ImportError::TooManyRules,
            ImportError::NotUtf8,
            ImportError::Nul,
            ImportError::Invalid(unparsed()),
            ImportError::Preset(Error::NotFound),
        ] {
            assert_eq!(problem((&error).into()), error.key(), "{error:?}");
        }
        let daemon = |error| Failure::Daemon {
            error,
            unfinished: false,
        };
        for failure in [
            Failure::NotEmpty,
            Failure::NothingChosen,
            Failure::Lockout(Vec::new()),
            Failure::Pending,
            Failure::Journal(String::new()),
            daemon(DaemonError::NotAuthorized),
            daemon(DaemonError::NotRunning),
            daemon(DaemonError::NotReady),
            daemon(DaemonError::Other(String::new())),
            Failure::Rejected {
                rule: String::new(),
                reason: String::new(),
                unfinished: false,
            },
        ] {
            assert_eq!(problem((&failure).into()), failure.key(), "{failure:?}");
        }
        for failure in [
            ApplyFailure::NotFound,
            ApplyFailure::Unparsed(1),
            ApplyFailure::Paused,
            ApplyFailure::Change(Failure::Pending),
            ApplyFailure::Change(daemon(DaemonError::NotAuthorized)),
        ] {
            assert_eq!(problem((&failure).into()), failure.key(), "{failure:?}");
        }
    }

    #[test]
    fn only_what_the_user_can_put_right_is_a_warning() {
        for key in ["notFound", "emptyName", "invalidName", "nameTaken"] {
            assert!(warns(key), "{key}");
        }
        for key in ["unwritable", "unparsed", "denied", ""] {
            assert!(!warns(key), "{key}");
        }
    }

    #[test]
    fn a_choice_of_the_ports_page_is_read_from_its_name() {
        assert_eq!(template_choice("block", ""), Some(Choice::Block));
        assert_eq!(
            template_choice("devices", "4,x,7"),
            Some(Choice::Devices(vec![DeviceHandle(4), DeviceHandle(7)]))
        );
        assert_eq!(
            template_choice("kind:storage", ""),
            Some(Choice::Kind(Kind::Storage))
        );
        assert_eq!(template_choice("regenerate", ""), Some(Choice::Regenerate));
        assert_eq!(template_choice("remove", ""), Some(Choice::Remove));
        assert_eq!(template_choice("kind:teapot", ""), None);
        assert_eq!(template_choice("no such template", ""), None);
    }

    #[test]
    fn the_page_names_the_edit_it_waits_to_send() {
        assert_eq!(pending_action("moveUp"), Action::MoveUp);
        assert_eq!(pending_action("delete"), Action::Delete);
        assert_eq!(pending_action("addRule"), Action::Add);
        assert_eq!(pending_action("addDevice"), Action::Add);
    }
}
