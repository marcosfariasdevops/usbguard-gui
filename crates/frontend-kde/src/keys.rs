//! The keys the QML matches: the session and core hand out enums, the QML has no Rust enum to match, so the bridges
//! turn each into a stable name here, at the frontend's edge, and read the names the pages send back. No key is
//! shown to the user.

use usbguard_gui_core::activity;
use usbguard_gui_core::apply::Live;
use usbguard_gui_core::devices::{self, Outcome};
use usbguard_gui_core::editor::{Action, split_list};
use usbguard_gui_core::guard::Certainty;
use usbguard_gui_core::policy::Scope;
use usbguard_gui_core::ports::templates::{Choice, Kind};
use usbguard_gui_core::ports::{Plugged, Side, Status};
use usbguard_gui_core::protection::{self, Protection, Wanted};
use usbguard_gui_core::rule::{Broad, Target};
use usbguard_gui_core::rules_view::RemoveOutcome;
use usbguard_gui_core::store;
use usbguard_gui_session::{
    Answer, DeviceAsk, DeviceChoice, DeviceHandle, DeviceTarget, Error, Guide, PresetAction,
    Problem, Section, StateIcon, StoreState, Tone,
};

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
/// handle that is no number is left out), `kind:<key>` ([`port_kind`]), `regenerate` or `remove`. `None` for any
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
            .and_then(port_kind_named)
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

/// The kind a port template keeps a port for.
pub const fn port_kind(kind: Kind) -> &'static str {
    match kind {
        Kind::Input => "input",
        Kind::Storage => "storage",
        Kind::Audio => "audio",
        Kind::Camera => "camera",
        Kind::Printer => "printer",
        Kind::Network => "network",
        Kind::SmartCard => "smartCard",
        Kind::Hub => "hub",
        Kind::Bluetooth => "bluetooth",
    }
}

/// The kind [`port_kind`] names; `None` for any other name.
pub fn port_kind_named(key: &str) -> Option<Kind> {
    Kind::ALL.into_iter().find(|kind| port_kind(*kind) == key)
}

/// What a device is, the same names as [`port_kind`] where they overlap.
pub const fn device_kind(kind: devices::Kind) -> &'static str {
    match kind {
        devices::Kind::Keyboard => "keyboard",
        devices::Kind::Mouse => "mouse",
        devices::Kind::Input => "input",
        devices::Kind::Storage => "storage",
        devices::Kind::Hub => "hub",
        devices::Kind::Bluetooth => "bluetooth",
        devices::Kind::Audio => "audio",
        devices::Kind::Camera => "camera",
        devices::Kind::Printer => "printer",
        devices::Kind::Network => "network",
        devices::Kind::SmartCard => "smartCard",
        devices::Kind::Other => "other",
    }
}

/// A side of the computer.
pub const fn side(side: Side) -> &'static str {
    match side {
        Side::Left => "left",
        Side::Right => "right",
        Side::Back => "back",
        Side::Front => "front",
    }
}

/// The side [`side`] names; `None` for any other name, which the Ports page sends for no side.
pub fn side_named(key: &str) -> Option<Side> {
    Side::ALL.into_iter().find(|s| side(*s) == key)
}

/// The protection state; a state the user can ask for has the same name ([`wanted`]).
pub const fn protection(state: Protection) -> &'static str {
    match state {
        Protection::Protected => "protected",
        Protection::Locked => "locked",
        Protection::Paused => "paused",
        Protection::Custom => "custom",
    }
}

/// A state the user can ask for.
pub const fn wanted(wanted: Wanted) -> &'static str {
    match wanted {
        Wanted::Protected => "protected",
        Wanted::Locked => "locked",
        Wanted::Paused => "paused",
    }
}

/// The state [`wanted`] names; `None` for any other name.
pub fn wanted_named(key: &str) -> Option<Wanted> {
    [Wanted::Protected, Wanted::Locked, Wanted::Paused]
        .into_iter()
        .find(|state| wanted(*state) == key)
}

/// The icon of the protection state, which `Main.qml` maps to a name of the icon theme.
pub const fn state_icon(icon: StateIcon) -> &'static str {
    match icon {
        StateIcon::Protected => "protected",
        StateIcon::Locked => "locked",
        StateIcon::Paused => "paused",
        StateIcon::Custom => "custom",
        StateIcon::Failed => "failed",
        StateIcon::NotConnected => "notConnected",
    }
}

/// The look of a banner.
pub const fn tone(tone: Tone) -> &'static str {
    match tone {
        Tone::Information => "information",
        Tone::Warning => "warning",
        Tone::Error => "error",
    }
}

/// A failed call of the daemon.
pub const fn daemon_error(error: &Error) -> &'static str {
    match error {
        Error::NotAuthorized => "denied",
        Error::NotRunning | Error::NotReady => "notRunning",
        _ => "error",
    }
}

/// How a change of the protection state ended.
pub const fn protect_outcome(outcome: &protection::Outcome) -> &'static str {
    match outcome {
        protection::Outcome::Done => "done",
        protection::Outcome::NeedsConfirmation { .. } => "confirm",
        protection::Outcome::NoHelper => "noHelper",
        protection::Outcome::Failed(error) => daemon_error(error),
        protection::Outcome::Busy => "busy",
    }
}

const fn confirm(certainty: Certainty) -> &'static str {
    match certainty {
        Certainty::Certain => "confirmCertain",
        Certainty::Possible => "confirmPossible",
    }
}

/// How Allow, Block or Allow always of a device ended.
pub const fn device_outcome(outcome: &Outcome) -> &'static str {
    match outcome {
        Outcome::Done => "done",
        Outcome::NeedsConfirmation { lockout, .. } => confirm(lockout.certainty),
        Outcome::Gone => "gone",
        Outcome::Busy => "busy",
        Outcome::Shadowed => "shadowed",
        Outcome::Failed { error, .. } => daemon_error(error),
    }
}

/// How Delete of a rule ended.
pub const fn remove_outcome(outcome: &RemoveOutcome) -> &'static str {
    match outcome {
        RemoveOutcome::Done => "done",
        RemoveOutcome::NeedsConfirmation { lockout, .. } => confirm(lockout.certainty),
        RemoveOutcome::Changed => "changed",
        RemoveOutcome::Busy => "busy",
        RemoveOutcome::Failed(error) => daemon_error(error),
    }
}

/// What a rule does with a device; `unreadable` for a rule that could not be read.
pub const fn rule_target(target: Option<Target>) -> &'static str {
    match target {
        Some(Target::Allow) => "allow",
        Some(Target::Block) => "block",
        Some(Target::Reject) => "reject",
        Some(Target::Match) => "match",
        Some(Target::Device) => "device",
        None => "unreadable",
    }
}

/// The target a preset's page asks for a rule (`allow`, `block`, `reject`); any other name gives `match`, which the
/// editor refuses as deciding nothing.
pub fn target_named(key: &str) -> Target {
    [Target::Allow, Target::Block, Target::Reject]
        .into_iter()
        .find(|target| rule_target(Some(*target)) == key)
        .unwrap_or(Target::Match)
}

/// A way a rule is broad.
pub const fn broad(kind: Broad) -> &'static str {
    match kind {
        Broad::Bare => "bare",
        Broad::InterfaceOnly => "interfaceOnly",
        Broad::NoId => "noId",
        Broad::Condition => "condition",
        Broad::Unappliable => "unappliable",
    }
}

/// What an entry of the activity tells of.
pub const fn activity_event(event: activity::Event) -> &'static str {
    match event {
        activity::Event::PluggedAllowed => "pluggedAllowed",
        activity::Event::PluggedBlocked => "pluggedBlocked",
        activity::Event::PluggedRejected => "pluggedRejected",
        activity::Event::Allow => "allow",
        activity::Event::AllowAlways => "allowAlways",
        activity::Event::Block => "block",
    }
}

/// Which rules are live after a rule change that was interrupted.
pub const fn live(live: Live) -> &'static str {
    match live {
        Live::Old => "old",
        Live::Target => "target",
        Live::Mixed => "mixed",
    }
}

/// Why the state file, the activity or the presets could not be read or written.
pub const fn store_problem(problem: &store::Problem) -> &'static str {
    match problem {
        store::Problem::Unreadable(_) => "unreadable",
        store::Problem::Newer(_) => "newer",
        store::Problem::Unwritable(_) => "unwritable",
    }
}

/// Whether the Helper's store of presets is known: `loading`, `unreadable`, or empty when it is.
pub const fn store_state(state: &StoreState) -> &'static str {
    match state {
        StoreState::Loading => "loading",
        StoreState::Known => "",
        StoreState::Unreadable(_) => "unreadable",
    }
}

/// A change of the presets, as the `finished` signal names it.
pub const fn preset_action(action: PresetAction) -> &'static str {
    match action {
        PresetAction::Create => "create",
        PresetAction::Generate => "generate",
        PresetAction::Rename => "rename",
        PresetAction::Duplicate => "duplicate",
        PresetAction::Remove => "remove",
        PresetAction::Import => "import",
        PresetAction::Export => "export",
        PresetAction::Save => "save",
        PresetAction::SaveAll => "saveAll",
        PresetAction::Discard => "discard",
    }
}

/// The guide page that shows; empty for none.
pub const fn guide(guide: Guide) -> &'static str {
    match guide {
        Guide::None => "",
        Guide::NotInstalled => "notInstalled",
        Guide::NotRunning => "notRunning",
        Guide::Incompatible => "incompatible",
        Guide::ReadsDenied => "readsDenied",
        Guide::Checking => "checking",
        Guide::Interrupted => "interrupted",
        Guide::Generate => "generate",
    }
}

/// The section `Main.qml` names; any other name is Devices, the first one.
pub fn section_named(key: &str) -> Section {
    match key {
        "rules" => Section::Rules,
        "presets" => Section::Presets,
        "ports" => Section::Ports,
        "activity" => Section::Activity,
        "settings" => Section::Settings,
        "about" => Section::About,
        _ => Section::Devices,
    }
}

/// What a click on a device's notification or on the status icon's menu chose (`allow`, `block`, `always`); any
/// other name asks to show the device.
pub fn device_choice(key: &str) -> DeviceChoice {
    match key {
        "allow" => DeviceChoice::Allow,
        "block" => DeviceChoice::Block,
        "always" => DeviceChoice::AllowAlways,
        _ => DeviceChoice::Show,
    }
}

/// What the window asks about a device it is told to show.
pub const fn device_ask(ask: DeviceAsk) -> &'static str {
    match ask {
        DeviceAsk::Nothing => "nothing",
        DeviceAsk::Look => "look",
        DeviceAsk::AllowAlways => "allowAlways",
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

    /// A name the QML sends back is read as the value it was made from, and any other name is none.
    #[test]
    fn a_name_the_page_sends_back_is_read_as_its_value() {
        for state in [Wanted::Protected, Wanted::Locked, Wanted::Paused] {
            assert_eq!(wanted_named(wanted(state)), Some(state));
        }
        assert_eq!(wanted_named("custom"), None);
        assert_eq!(wanted_named(""), None);
        for s in Side::ALL {
            assert_eq!(side_named(side(s)), Some(s));
        }
        assert_eq!(side_named(""), None);
        for kind in Kind::ALL {
            assert_eq!(port_kind_named(port_kind(kind)), Some(kind));
        }
        assert_eq!(port_kind_named("teapot"), None);
    }

    #[test]
    fn a_section_is_read_from_its_name_and_any_other_is_devices() {
        assert_eq!(section_named("devices"), Section::Devices);
        assert_eq!(section_named("rules"), Section::Rules);
        assert_eq!(section_named("presets"), Section::Presets);
        assert_eq!(section_named("ports"), Section::Ports);
        assert_eq!(section_named("activity"), Section::Activity);
        assert_eq!(section_named("settings"), Section::Settings);
        assert_eq!(section_named("about"), Section::About);
        assert_eq!(section_named("nonsense"), Section::Devices);
    }

    #[test]
    fn a_device_choice_is_read_from_its_name_and_any_other_shows_the_device() {
        assert_eq!(device_choice("allow"), DeviceChoice::Allow);
        assert_eq!(device_choice("block"), DeviceChoice::Block);
        assert_eq!(device_choice("always"), DeviceChoice::AllowAlways);
        assert_eq!(device_choice(""), DeviceChoice::Show);
        assert_eq!(device_choice("other"), DeviceChoice::Show);
    }

    #[test]
    fn a_target_is_read_from_its_name_and_any_other_decides_nothing() {
        assert_eq!(target_named("allow"), Target::Allow);
        assert_eq!(target_named("block"), Target::Block);
        assert_eq!(target_named("reject"), Target::Reject);
        assert_eq!(target_named("device"), Target::Match);
        assert_eq!(target_named("nonsense"), Target::Match);
        assert_eq!(rule_target(None), "unreadable");
    }

    /// The logs name an outcome as the QML does.
    #[test]
    fn an_outcome_has_the_name_core_logs() {
        use usbguard_gui_core::guard::{Lockout, When};

        let lockout = |certainty| Lockout {
            certainty,
            when: When::Now,
            devices: Vec::new(),
        };
        let errors = || {
            [
                Error::NotAuthorized,
                Error::NotRunning,
                Error::NotReady,
                Error::Other(String::new()),
            ]
        };
        let mut device = vec![
            Outcome::Done,
            Outcome::Gone,
            Outcome::Busy,
            Outcome::Shadowed,
        ];
        let mut removal = vec![
            RemoveOutcome::Done,
            RemoveOutcome::Changed,
            RemoveOutcome::Busy,
        ];
        let mut protect = vec![
            protection::Outcome::Done,
            protection::Outcome::NoHelper,
            protection::Outcome::Busy,
            protection::Outcome::NeedsConfirmation {
                lockout: lockout(Certainty::Certain),
                names: Vec::new(),
            },
        ];
        for certainty in [Certainty::Certain, Certainty::Possible] {
            device.push(Outcome::NeedsConfirmation {
                lockout: lockout(certainty),
                names: Vec::new(),
            });
            removal.push(RemoveOutcome::NeedsConfirmation {
                lockout: lockout(certainty),
                names: Vec::new(),
            });
        }
        for error in errors() {
            device.push(Outcome::Failed {
                error: error.clone(),
                policy_changed: false,
            });
            removal.push(RemoveOutcome::Failed(error.clone()));
            protect.push(protection::Outcome::Failed(error));
        }
        for outcome in &device {
            assert_eq!(device_outcome(outcome), outcome.key(), "{outcome:?}");
        }
        for outcome in &removal {
            assert_eq!(remove_outcome(outcome), outcome.key(), "{outcome:?}");
        }
        for outcome in &protect {
            assert_eq!(protect_outcome(outcome), outcome.key(), "{outcome:?}");
        }
        for problem in [
            store::Problem::Unreadable(String::new()),
            store::Problem::Newer(2),
            store::Problem::Unwritable(String::new()),
        ] {
            assert_eq!(store_problem(&problem), problem.key(), "{problem:?}");
        }
    }
}
