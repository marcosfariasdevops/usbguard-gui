//! The keys the QML matches: the session and core hand out enums, the QML has no Rust enum to match, so the bridges
//! turn each into a stable name here, at the frontend's edge, and read the names the pages send back. No key is
//! shown to the user.

use usbguard_gui_core::activity;
use usbguard_gui_core::devices::{self, Outcome};
use usbguard_gui_core::editor::{Action, changes_to, split_list};
use usbguard_gui_core::mark::Mark;
use usbguard_gui_core::ports::dialog::Along;
use usbguard_gui_core::ports::templates::{Choice, Kind};
use usbguard_gui_core::ports::{Side, Status};
use usbguard_gui_core::presets::NameMode;
use usbguard_gui_core::protection::{self, Protection, Wanted};
use usbguard_gui_core::rule::Target;
use usbguard_gui_core::rules_view::RemoveOutcome;
use usbguard_gui_core::store;
use usbguard_gui_session::{
    Answer, DeviceAsk, DeviceChoice, DeviceHandle, Error, Guide, PresetAction, Problem, Section,
    StateIcon, StoreState, Tone,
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

/// KDE's 64px camera-web icon has an invalid SVG path (a circle written as a path without d).
/// Use the themed video camera icon instead; the device kind and other frontends are unchanged.
pub const fn device_icon(kind: devices::Kind) -> &'static str {
    match kind {
        devices::Kind::Camera => "camera-video",
        _ => kind.icon(),
    }
}

/// What a device is, the same names as [`port_kind`] where they overlap.
/// The group of the devices list a device is in.
pub const fn device_group(group: devices::Group) -> &'static str {
    match group {
        devices::Group::Blocked => "blocked",
        devices::Group::Allowed => "allowed",
    }
}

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

/// Which way a port's move buttons go, for the page's icons.
pub const fn along(along: Along) -> &'static str {
    match along {
        Along::Across => "across",
        Along::Down => "down",
    }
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

/// What the Presets page's name dialog is asked for, by the name the page uses.
pub fn name_mode_named(key: &str) -> Option<NameMode> {
    Some(match key {
        "new" => NameMode::New,
        "generate" => NameMode::Generate,
        "rename" => NameMode::Rename,
        "duplicate" => NameMode::Duplicate,
        "saveLive" => NameMode::SaveLive,
        _ => return None,
    })
}

/// The icon of a mark, a name of the icon theme: the one place KDE says what a device, a rule or an entry of the
/// activity that is allowed, blocked, rejected or unreadable looks like. The words next to it always say the same.
pub const fn mark_icon(mark: Mark) -> &'static str {
    match mark {
        Mark::Allowed => "emblem-success",
        Mark::Blocked => "emblem-locked",
        Mark::Rejected => "emblem-error",
        Mark::Matches => "view-filter",
        Mark::Unreadable => "dialog-warning",
        Mark::Unknown => "dialog-question",
    }
}

/// The icon of what is in a port taken together: its mark's, or the removable drive of an empty one.
pub const fn status_icon(status: Status) -> &'static str {
    match status.mark() {
        Some(mark) => mark_icon(mark),
        None => "drive-removable-media-usb",
    }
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

/// How grave what a banner or a result tells is, which a page shows as its kind of message.
pub const fn tone(tone: Tone) -> &'static str {
    match tone {
        Tone::Information => "information",
        Tone::Positive => "positive",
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
        protection::Outcome::NeedsConfirmation { .. } => "asked",
        protection::Outcome::NoHelper => "noHelper",
        protection::Outcome::Failed(error) => daemon_error(error),
        protection::Outcome::Busy => "busy",
    }
}

/// How Allow, Block or Allow always of a device ended; `asked` when the session asks before a Block that may leave no
/// keyboard or mouse.
pub const fn device_outcome(outcome: &Outcome) -> &'static str {
    match outcome {
        Outcome::Done => "done",
        Outcome::NeedsConfirmation { .. } => "asked",
        Outcome::Gone => "gone",
        Outcome::Busy => "busy",
        Outcome::Shadowed => "shadowed",
        Outcome::Failed { error, .. } => daemon_error(error),
    }
}

/// How Delete of a rule ended; `asked` as for a device.
pub const fn remove_outcome(outcome: &RemoveOutcome) -> &'static str {
    match outcome {
        RemoveOutcome::Done => "done",
        RemoveOutcome::NeedsConfirmation { .. } => "asked",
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

/// The target a preset's page asks for a rule, by the name `rule_target` gives it; `None` for a name of none that
/// Change to offers (core's `changes_to`).
pub fn target_named(key: &str) -> Option<Target> {
    [
        Target::Allow,
        Target::Block,
        Target::Reject,
        Target::Match,
        Target::Device,
    ]
    .into_iter()
    .filter(|target| changes_to(*target))
    .find(|target| rule_target(Some(*target)) == key)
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
    use usbguard_gui_core::guard::Certainty;

    #[test]
    fn camera_uses_the_video_icon_and_other_devices_keep_their_icons() {
        assert_eq!(device_icon(devices::Kind::Camera), "camera-video");
        assert_eq!(
            device_icon(devices::Kind::Keyboard),
            devices::Kind::Keyboard.icon()
        );
    }

    #[test]
    fn every_mark_has_its_icon_and_an_empty_port_the_drive() {
        let icons: Vec<_> = [
            Mark::Allowed,
            Mark::Blocked,
            Mark::Rejected,
            Mark::Matches,
            Mark::Unreadable,
            Mark::Unknown,
        ]
        .map(mark_icon)
        .to_vec();
        assert_eq!(
            icons,
            [
                "emblem-success",
                "emblem-locked",
                "emblem-error",
                "view-filter",
                "dialog-warning",
                "dialog-question"
            ]
        );
        assert_eq!(status_icon(Status::Empty), "drive-removable-media-usb");
        assert_eq!(status_icon(Status::Allowed), "emblem-success");
    }

    #[test]
    fn an_answer_is_named_by_its_problem_or_as_its_signal_names_done() {
        assert_eq!(answer(&Answer::done(None), "ok"), "ok");
        assert_eq!(answer(&Answer::done(None), ""), "");
        assert_eq!(
            answer(&Answer::failed(Problem::Lockout, None), "done"),
            "lockout"
        );
    }

    /// Each error of core reaches the QML under the name of its problem.
    #[test]
    fn an_error_is_named_by_its_problem() {
        use usbguard_gui_core::active::Failure as ApplyFailure;
        use usbguard_gui_core::editor::EditError;
        use usbguard_gui_core::first_run::Failure;
        use usbguard_gui_core::guard::{Lockout, When};
        use usbguard_gui_core::presets::{Error, ImportError, NameProblem};
        use usbguard_gui_core::rule::parse_rule;
        use usbguard_gui_session::Error as DaemonError;

        let unparsed = || parse_rule("no rule").expect_err("not a rule");
        for (error, name) in [
            (EditError::NotFound, "notFound"),
            (EditError::Changed, "changed"),
            (EditError::AtEdge, "atEdge"),
            (EditError::Empty, "empty"),
            (EditError::NotOneRule, "notOneRule"),
            (EditError::Invalid(unparsed()), "invalidRule"),
            (EditError::Nul, "nul"),
            (EditError::NotDeciding, "notDeciding"),
            (EditError::Gone, "gone"),
            (EditError::TooLarge, "tooLarge"),
            (EditError::TooManyRules, "tooManyRules"),
            (
                EditError::Lockout {
                    lockout: Lockout {
                        certainty: Certainty::Certain,
                        when: When::Now,
                        devices: Vec::new(),
                    },
                    names: Vec::new(),
                },
                "lockout",
            ),
            (EditError::Unwritable(String::new()), "unwritable"),
        ] {
            assert_eq!(problem((&error).into()), name, "{error:?}");
        }
        for (error, name) in [
            (Error::Name(NameProblem::Empty), "emptyName"),
            (Error::Name(NameProblem::Invalid), "invalidName"),
            (Error::Name(NameProblem::Taken), "nameTaken"),
            (Error::NotFound, "notFound"),
            (Error::Unwritable(String::new()), "unwritable"),
            (Error::Unparsed(1), "unparsed"),
        ] {
            assert_eq!(problem((&error).into()), name, "{error:?}");
        }
        for (error, name) in [
            (ImportError::Unreadable(String::new()), "unreadable"),
            (ImportError::NotRegular, "notRegular"),
            (ImportError::TooLarge, "tooLarge"),
            (ImportError::TooManyRules, "tooManyRules"),
            (ImportError::NotUtf8, "notUtf8"),
            (ImportError::Nul, "nul"),
            (ImportError::Invalid(unparsed()), "invalidRule"),
            (ImportError::Preset(Error::NotFound), "preset"),
        ] {
            assert_eq!(problem((&error).into()), name, "{error:?}");
        }
        let daemon = |error| Failure::Daemon {
            error,
            unfinished: false,
        };
        for (failure, name) in [
            (Failure::NotEmpty, "notEmpty"),
            (Failure::NothingChosen, "nothingChosen"),
            (Failure::Lockout(Vec::new()), "lockout"),
            (Failure::Pending, "pending"),
            (Failure::Journal(String::new()), "journal"),
            (daemon(DaemonError::NotAuthorized), "denied"),
            (daemon(DaemonError::NotRunning), "notRunning"),
            (daemon(DaemonError::NotReady), "notRunning"),
            (daemon(DaemonError::Other(String::new())), "error"),
            (
                Failure::Rejected {
                    rule: String::new(),
                    reason: String::new(),
                    unfinished: false,
                },
                "rejected",
            ),
        ] {
            assert_eq!(problem((&failure).into()), name, "{failure:?}");
        }
        for (failure, name) in [
            (ApplyFailure::NotFound, "notFound"),
            (ApplyFailure::Unparsed(1), "unparsed"),
            (ApplyFailure::Paused, "paused"),
            (ApplyFailure::Change(Failure::Pending), "pending"),
            (
                ApplyFailure::Change(daemon(DaemonError::NotAuthorized)),
                "denied",
            ),
        ] {
            assert_eq!(problem((&failure).into()), name, "{failure:?}");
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

    /// A name the QML sends back is read as the value it was made from, and any other name is none.
    #[test]
    fn a_name_the_page_sends_back_is_read_as_its_value() {
        for state in [Wanted::Protected, Wanted::Locked, Wanted::Paused] {
            assert_eq!(wanted_named(wanted(state)), Some(state));
        }
        assert_eq!(wanted_named("custom"), None);
        assert_eq!(wanted_named(""), None);
        for kind in Kind::ALL {
            assert_eq!(port_kind_named(port_kind(kind)), Some(kind));
        }
        assert_eq!(port_kind_named("teapot"), None);
        assert_eq!(name_mode_named("saveLive"), Some(NameMode::SaveLive));
        assert_eq!(name_mode_named("rename"), Some(NameMode::Rename));
        assert_eq!(name_mode_named("teapot"), None);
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
        assert_eq!(target_named("allow"), Some(Target::Allow));
        assert_eq!(target_named("block"), Some(Target::Block));
        assert_eq!(target_named("reject"), Some(Target::Reject));
        assert_eq!(
            target_named("device"),
            None,
            "Change to offers no such target"
        );
        assert_eq!(target_named("nonsense"), None);
        assert_eq!(rule_target(None), "unreadable");
    }

    /// The names of the outcomes, which the pages switch on.
    #[test]
    fn an_outcome_has_the_name_the_page_matches() {
        use usbguard_gui_core::guard::{Lockout, When};

        let lockout = |certainty| Lockout {
            certainty,
            when: When::Now,
            devices: Vec::new(),
        };
        let asks = |certainty| Outcome::NeedsConfirmation {
            lockout: lockout(certainty),
            names: Vec::new(),
        };
        let failed = |error| Outcome::Failed {
            error,
            policy_changed: false,
        };
        for (outcome, name) in [
            (Outcome::Done, "done"),
            (asks(Certainty::Certain), "asked"),
            (asks(Certainty::Possible), "asked"),
            (Outcome::Gone, "gone"),
            (Outcome::Busy, "busy"),
            (Outcome::Shadowed, "shadowed"),
            (failed(Error::NotAuthorized), "denied"),
            (failed(Error::NotRunning), "notRunning"),
            (failed(Error::NotReady), "notRunning"),
            (failed(Error::Other(String::new())), "error"),
        ] {
            assert_eq!(device_outcome(&outcome), name, "{outcome:?}");
        }
        let asks = |certainty| RemoveOutcome::NeedsConfirmation {
            lockout: lockout(certainty),
            names: Vec::new(),
        };
        for (outcome, name) in [
            (RemoveOutcome::Done, "done"),
            (asks(Certainty::Certain), "asked"),
            (asks(Certainty::Possible), "asked"),
            (RemoveOutcome::Changed, "changed"),
            (RemoveOutcome::Busy, "busy"),
            (RemoveOutcome::Failed(Error::NotAuthorized), "denied"),
            (RemoveOutcome::Failed(Error::NotRunning), "notRunning"),
            (RemoveOutcome::Failed(Error::NotReady), "notRunning"),
            (RemoveOutcome::Failed(Error::Other(String::new())), "error"),
        ] {
            assert_eq!(remove_outcome(&outcome), name, "{outcome:?}");
        }
        let asks = |certainty| protection::Outcome::NeedsConfirmation {
            lockout: lockout(certainty),
            names: Vec::new(),
        };
        for (outcome, name) in [
            (protection::Outcome::Done, "done"),
            (asks(Certainty::Certain), "asked"),
            (asks(Certainty::Possible), "asked"),
            (protection::Outcome::NoHelper, "noHelper"),
            (protection::Outcome::Busy, "busy"),
            (protection::Outcome::Failed(Error::NotAuthorized), "denied"),
            (protection::Outcome::Failed(Error::NotRunning), "notRunning"),
            (protection::Outcome::Failed(Error::NotReady), "notRunning"),
            (
                protection::Outcome::Failed(Error::Other(String::new())),
                "error",
            ),
        ] {
            assert_eq!(protect_outcome(&outcome), name, "{outcome:?}");
        }
        for (problem, name) in [
            (store::Problem::Unreadable(String::new()), "unreadable"),
            (store::Problem::Newer(2), "newer"),
            (store::Problem::Unwritable(String::new()), "unwritable"),
        ] {
            assert_eq!(store_problem(&problem), name, "{problem:?}");
        }
    }

    /// The names the QML matches, each as the pages write it: nothing else ties the two.
    #[test]
    fn a_kind_and_a_side_have_the_names_the_qml_matches() {
        for (kind, name) in [
            (devices::Kind::Keyboard, "keyboard"),
            (devices::Kind::Mouse, "mouse"),
            (devices::Kind::Input, "input"),
            (devices::Kind::Storage, "storage"),
            (devices::Kind::Hub, "hub"),
            (devices::Kind::Bluetooth, "bluetooth"),
            (devices::Kind::Audio, "audio"),
            (devices::Kind::Camera, "camera"),
            (devices::Kind::Printer, "printer"),
            (devices::Kind::Network, "network"),
            (devices::Kind::SmartCard, "smartCard"),
            (devices::Kind::Other, "other"),
        ] {
            assert_eq!(device_kind(kind), name);
        }
        for (kind, name) in [
            (Kind::Input, "input"),
            (Kind::Storage, "storage"),
            (Kind::Audio, "audio"),
            (Kind::Camera, "camera"),
            (Kind::Printer, "printer"),
            (Kind::Network, "network"),
            (Kind::SmartCard, "smartCard"),
            (Kind::Hub, "hub"),
            (Kind::Bluetooth, "bluetooth"),
        ] {
            assert_eq!(port_kind(kind), name);
        }
        for (s, name) in [
            (Side::Left, "left"),
            (Side::Right, "right"),
            (Side::Back, "back"),
            (Side::Front, "front"),
        ] {
            assert_eq!(side(s), name);
        }
    }

    #[test]
    fn a_state_has_the_name_the_qml_matches() {
        for (icon, name) in [
            (StateIcon::Protected, "protected"),
            (StateIcon::Locked, "locked"),
            (StateIcon::Paused, "paused"),
            (StateIcon::Custom, "custom"),
            (StateIcon::Failed, "failed"),
            (StateIcon::NotConnected, "notConnected"),
        ] {
            assert_eq!(state_icon(icon), name);
        }
        for (state, name) in [
            (Protection::Protected, "protected"),
            (Protection::Locked, "locked"),
            (Protection::Paused, "paused"),
            (Protection::Custom, "custom"),
        ] {
            assert_eq!(protection(state), name);
        }
        for (state, name) in [
            (Wanted::Protected, "protected"),
            (Wanted::Locked, "locked"),
            (Wanted::Paused, "paused"),
        ] {
            assert_eq!(wanted(state), name);
        }
        for (look, name) in [
            (Tone::Information, "information"),
            (Tone::Positive, "positive"),
            (Tone::Warning, "warning"),
            (Tone::Error, "error"),
        ] {
            assert_eq!(tone(look), name);
        }
    }

    #[test]
    fn a_rule_and_an_entry_of_the_activity_have_the_names_the_qml_matches() {
        for (event, name) in [
            (activity::Event::PluggedAllowed, "pluggedAllowed"),
            (activity::Event::PluggedBlocked, "pluggedBlocked"),
            (activity::Event::PluggedRejected, "pluggedRejected"),
            (activity::Event::Allow, "allow"),
            (activity::Event::AllowAlways, "allowAlways"),
            (activity::Event::Block, "block"),
        ] {
            assert_eq!(activity_event(event), name);
        }
    }

    #[test]
    fn what_a_page_shows_has_the_name_the_qml_matches() {
        for (state, name) in [
            (StoreState::Loading, "loading"),
            (StoreState::Known, ""),
            (StoreState::Unreadable(String::new()), "unreadable"),
        ] {
            assert_eq!(store_state(&state), name);
        }
        for (action, name) in [
            (PresetAction::Create, "create"),
            (PresetAction::Generate, "generate"),
            (PresetAction::Rename, "rename"),
            (PresetAction::Duplicate, "duplicate"),
            (PresetAction::Remove, "remove"),
            (PresetAction::Import, "import"),
            (PresetAction::Export, "export"),
            (PresetAction::Save, "save"),
            (PresetAction::SaveAll, "saveAll"),
            (PresetAction::Discard, "discard"),
        ] {
            assert_eq!(preset_action(action), name);
        }
        for (page, name) in [
            (Guide::None, ""),
            (Guide::NotInstalled, "notInstalled"),
            (Guide::NotRunning, "notRunning"),
            (Guide::Incompatible, "incompatible"),
            (Guide::ReadsDenied, "readsDenied"),
            (Guide::Checking, "checking"),
            (Guide::Interrupted, "interrupted"),
            (Guide::Generate, "generate"),
        ] {
            assert_eq!(guide(page), name);
        }
        for (ask, name) in [
            (DeviceAsk::Nothing, "nothing"),
            (DeviceAsk::Look, "look"),
            (DeviceAsk::AllowAlways, "allowAlways"),
        ] {
            assert_eq!(device_ask(ask), name);
        }
        for (target, name) in [
            (Some(Target::Allow), "allow"),
            (Some(Target::Block), "block"),
            (Some(Target::Reject), "reject"),
            (Some(Target::Match), "match"),
            (Some(Target::Device), "device"),
            (None, "unreadable"),
        ] {
            assert_eq!(rule_target(target), name);
        }
    }
}
