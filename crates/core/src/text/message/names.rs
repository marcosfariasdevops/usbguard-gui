//! Names of things: device and protection states, how a device is connected, rule targets and reach, what the Rules page says in place of its list, port sides and status, activity events, and what Paused does and how it ends.

use super::super::{Entry, tr, trn};
use super::Message;
use super::pages::{self, devices};
use crate::activity::Event;
use crate::daemon::DeviceTarget;
use crate::devices::Link;
use crate::ports::{Side, Status};
use crate::protection::Protection;
use crate::rule::Target;
use crate::rules_view::{Reach, Status as RulesStatus};

impl Message {
    /// How a device is connected in words; `None` when the daemon does not say.
    #[must_use]
    pub fn link(link: &Link) -> Option<Self> {
        match link {
            Link::BuiltIn => Some(Self::LinkBuiltIn),
            Link::Computer => Some(Self::LinkComputer),
            Link::Hub(hub) => Some(Self::LinkHub { hub: hub.clone() }),
            Link::Unknown => None,
        }
    }

    /// What a rule does; a rule that could not be read has no target.
    #[must_use]
    pub const fn rule_target(target: Option<Target>) -> Self {
        match target {
            Some(target) => Self::RuleTarget(target),
            None => Self::RuleUnreadable,
        }
    }

    /// What the Rules page says in place of the list.
    #[must_use]
    pub const fn rules_status(status: RulesStatus) -> Self {
        Self::Fixed(pages::Fixed::Devices(match status {
            RulesStatus::NotConnected => devices::Fixed::RulesNotConnected,
            RulesStatus::Loading => devices::Fixed::LoadingRules,
            RulesStatus::Empty => devices::Fixed::NoRules,
        }))
    }

    /// What the Rules page adds below [`Message::rules_status`], if anything.
    #[must_use]
    pub const fn rules_status_explained(status: RulesStatus) -> Option<Self> {
        match status {
            RulesStatus::Empty => Some(Self::Fixed(pages::Fixed::Devices(
                devices::Fixed::NoRulesExplained,
            ))),
            RulesStatus::NotConnected | RulesStatus::Loading => None,
        }
    }

    /// The state of a device as a port's list gives it ([`crate::ports::Plugged::state`]): what the
    /// daemon does with it, or that the daemon does not list it.
    #[must_use]
    pub const fn plugged_state(state: Option<DeviceTarget>) -> Self {
        match state {
            Some(state) => Self::DeviceState(state),
            None => Self::DeviceUnlisted,
        }
    }
}

pub fn device_state(state: DeviceTarget) -> Entry {
    match state {
        DeviceTarget::Allow => tr("@label device state", "Allowed"),
        DeviceTarget::Block => tr("@label device state", "Blocked"),
        DeviceTarget::Reject => tr("@label device state", "Rejected"),
    }
}

pub fn device_unlisted() -> Entry {
    tr("@label device state", "Not listed by USBGuard")
}

pub fn port_status(status: Status) -> Entry {
    match status {
        Status::Empty => tr("@label port state", "Empty"),
        Status::Allowed => tr("@label port state", "Allowed"),
        Status::Blocked => tr("@label port state", "Blocked"),
        Status::Unknown => tr("@label port state", "Not listed by USBGuard"),
    }
}

pub fn port_side(side: Side) -> Entry {
    match side {
        Side::Left => tr("@label side of the computer", "Left"),
        Side::Right => tr("@label side of the computer", "Right"),
        Side::Back => tr("@label side of the computer", "Back"),
        Side::Front => tr("@label side of the computer", "Front"),
    }
}

pub fn link_built_in() -> Entry {
    tr("@info how a device is connected", "Built in")
}

pub fn link_computer() -> Entry {
    tr(
        "@info how a device is connected",
        "Plugged into the computer",
    )
}

pub fn link_hub(hub: &str) -> Entry {
    if hub.is_empty() {
        tr("@info how a device is connected", "Behind a hub")
    } else {
        tr(
            "@info how a device is connected, {hub} is the hub's name",
            "Behind hub “{hub}”",
        )
        .with("hub", hub)
    }
}

pub fn rule_target(target: Target) -> Entry {
    match target {
        Target::Allow => tr("@label what a rule does", "Allow"),
        Target::Block => tr("@label what a rule does", "Block"),
        Target::Reject => tr("@label what a rule does", "Reject"),
        Target::Match => tr("@label a rule that decides nothing", "Match only"),
        Target::Device => tr("@label a rule that decides nothing", "Device only"),
    }
}

pub fn rule_unreadable() -> Entry {
    tr("@label a rule this app cannot read", "Unreadable rule")
}

pub fn rule_reach(reach: Reach) -> Entry {
    match reach {
        Reach::EveryDevice => tr("@info the rule matches every device", "every device"),
        Reach::ThisUnit => tr(
            "@info the rule matches one device by its serial number",
            "this device only",
        ),
        Reach::AnyOfModel => tr(
            "@info the rule names a model and no serial number",
            "any device of this model",
        ),
        Reach::Unknown | Reach::Narrowed => tr(
            "@info the rule matches devices by something other than a model",
            "devices that match",
        ),
        Reach::NoDevice => tr(
            "@info the rule matches nothing: its ID has capital letters, and USBGuard only matches an ID written in lower case",
            "no device (its ID is not in lower case)",
        ),
    }
}

pub fn activity_event(event: Event) -> Entry {
    match event {
        Event::PluggedAllowed => tr(
            "@info a device was plugged in and USBGuard allowed it",
            "Plugged in and allowed",
        ),
        Event::PluggedBlocked => tr(
            "@info a device was plugged in and USBGuard blocked it",
            "Plugged in and blocked",
        ),
        Event::PluggedRejected => tr(
            "@info a device was plugged in and USBGuard rejected it",
            "Plugged in and rejected",
        ),
        Event::Allow => tr("@info the user chose Allow for a device", "You chose Allow"),
        Event::AllowAlways => tr(
            "@info the user chose Allow always for a device",
            "You chose Allow always",
        ),
        Event::Block => tr("@info the user chose Block for a device", "You chose Block"),
    }
}

pub fn protection_name(protection: Protection, left: &str) -> Entry {
    match protection {
        Protection::Protected => tr("@label protection state", "Protected"),
        Protection::Locked => tr("@label protection state", "Locked"),
        Protection::Paused if left.is_empty() => tr("@label protection state", "Paused"),
        Protection::Paused => tr(
            "@label protection state, {left} is how long it has left",
            "Paused ({left})",
        )
        .with("left", left),
        Protection::Custom => tr("@label protection state", "Custom"),
    }
}

pub fn protection_failed() -> Entry {
    tr(
        "@label protection state",
        "Protection could not be turned back on",
    )
}

pub fn protection_not_connected() -> Entry {
    tr("@label protection state", "Not connected")
}

pub fn protection_hint(protection: Protection, left: &str) -> Entry {
    match protection {
        Protection::Protected => tr(
            "@info:tooltip",
            "USBGuard decides by the policy; unknown devices are blocked.",
        ),
        Protection::Locked => tr(
            "@info:tooltip",
            "Every device plugged in from now on is blocked. Devices already connected keep working.",
        ),
        Protection::Paused if left.is_empty() => tr(
            "@info:tooltip",
            "Devices no rule matches are allowed when plugged in. Block rules still apply.",
        ),
        Protection::Paused => tr(
            "@info:tooltip {left} is how long Paused has left",
            "Devices no rule matches are allowed when plugged in. Block rules still apply. {left}",
        )
        .with("left", left),
        Protection::Custom => tr(
            "@info:tooltip",
            "USBGuard runs with settings the app did not make. Open the window for details.",
        ),
    }
}

pub fn protection_not_connected_hint() -> Entry {
    tr(
        "@info:tooltip",
        "The app cannot reach the USBGuard service.",
    )
}

pub fn protection_end_failed_hint() -> Entry {
    tr(
        "@info:tooltip",
        "Paused could not be ended. The USBGuard GUI helper tries again.",
    )
}

pub fn pause_explained() -> Entry {
    tr(
        "@info",
        "While Paused, a USB device that no rule matches is allowed when it is plugged in. Block rules still apply. Paused ends on its own, also when the app is not running, and when the screen locks. It asks for the administrator's password each time.",
    )
}

pub fn pause_length(minutes: u64) -> Entry {
    match minutes {
        0 => tr("@option:radio", "Until logout"),
        5 => tr("@option:radio", "For 5 minutes"),
        60 => tr("@option:radio", "For 1 hour"),
        _ => tr("@option:radio", "For 15 minutes"),
    }
}

pub fn pause_logout_status() -> Entry {
    tr("@info", "Protection is paused until you log out.")
}

pub fn quit_explained(minutes: u64, background: bool) -> Entry {
    match (minutes, background) {
        (0, true) => tr(
            "@info",
            "The USBGuard service keeps protecting this computer, but you will get no notifications about blocked devices until you start the app again.",
        ),
        (0, false) => tr(
            "@info",
            "The USBGuard service keeps protecting this computer, and the USBGuard GUI app that is running in the background keeps sending the notifications.",
        ),
        (minutes, true) => trn(
            "@info {count} is a number of minutes",
            "Paused goes on after you quit and ends on its own in {count} minute. You will get no notifications about blocked devices until you start the app again.",
            "Paused goes on after you quit and ends on its own in {count} minutes. You will get no notifications about blocked devices until you start the app again.",
            minutes,
        ),
        (minutes, false) => trn(
            "@info {count} is a number of minutes",
            "Paused goes on after you quit and ends on its own in {count} minute. The USBGuard GUI app that is running in the background keeps sending the notifications.",
            "Paused goes on after you quit and ends on its own in {count} minutes. The USBGuard GUI app that is running in the background keeps sending the notifications.",
            minutes,
        ),
    }
}

pub fn paused_ended(late: bool) -> Entry {
    if late {
        tr(
            "@info",
            "Paused ended while the app was not running. Devices that no rule matches are blocked again.",
        )
    } else {
        tr("@info", "Devices that no rule matches are blocked again.")
    }
}

/// One message of each of this file's variants, with values.
#[cfg(all(test, feature = "catalog"))]
pub fn samples() -> Vec<Message> {
    let mut all = vec![
        Message::DeviceUnlisted,
        Message::LinkBuiltIn,
        Message::LinkComputer,
        Message::LinkHub { hub: "Dock".into() },
        Message::LinkHub { hub: String::new() },
        Message::RuleUnreadable,
        Message::ProtectionFailed,
        Message::ProtectionNotConnected,
        Message::ProtectionNotConnectedHint,
        Message::ProtectionEndFailedHint,
        Message::PauseExplained,
        Message::QuitExplained {
            minutes: 0,
            background: true,
        },
        Message::QuitExplained {
            minutes: 0,
            background: false,
        },
        Message::QuitExplained {
            minutes: 1,
            background: true,
        },
        Message::QuitExplained {
            minutes: 5,
            background: false,
        },
        Message::PausedEnded { late: true },
        Message::PausedEnded { late: false },
    ];
    all.push(Message::PauseLogoutStatus);
    all.extend(crate::protection::pause_choices().map(crate::protection::PauseChoice::words));
    all.extend(
        [
            DeviceTarget::Allow,
            DeviceTarget::Block,
            DeviceTarget::Reject,
        ]
        .map(Message::DeviceState),
    );
    all.extend(
        [
            Status::Empty,
            Status::Allowed,
            Status::Blocked,
            Status::Unknown,
        ]
        .map(Message::PortStatus),
    );
    all.extend(Side::ALL.map(Message::PortSide));
    all.extend(
        [
            Target::Allow,
            Target::Block,
            Target::Reject,
            Target::Match,
            Target::Device,
        ]
        .map(Message::RuleTarget),
    );
    all.extend(
        [
            Reach::EveryDevice,
            Reach::ThisUnit,
            Reach::AnyOfModel,
            Reach::Narrowed,
            Reach::NoDevice,
        ]
        .map(Message::RuleReach),
    );
    all.extend(
        [
            Event::PluggedAllowed,
            Event::PluggedBlocked,
            Event::PluggedRejected,
            Event::Allow,
            Event::AllowAlways,
            Event::Block,
        ]
        .map(Message::ActivityEvent),
    );
    for protection in [
        Protection::Protected,
        Protection::Locked,
        Protection::Paused,
        Protection::Custom,
    ] {
        for left in ["", "Paused ends on its own in 5 minutes."] {
            all.push(Message::ProtectionName {
                protection,
                left: left.into(),
            });
            all.push(Message::ProtectionHint {
                protection,
                left: left.into(),
            });
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::{Message, RulesStatus as Status};
    use crate::text::Text;

    fn said(message: Option<Message>) -> String {
        message.map_or_else(String::new, |m| Text::english().show(&m).text)
    }

    #[test]
    fn the_rules_page_says_why_it_has_no_list_and_explains_only_no_rules() {
        let say = |status| said(Some(Message::rules_status(status)));
        assert_eq!(
            say(Status::NotConnected),
            "The rules are shown while USBGuard is connected"
        );
        assert_eq!(say(Status::Loading), "Loading the rules…");
        assert_eq!(say(Status::Empty), "There are no rules");
        assert_eq!(Message::rules_status_explained(Status::NotConnected), None);
        assert_eq!(Message::rules_status_explained(Status::Loading), None);
        assert_eq!(
            said(Message::rules_status_explained(Status::Empty)),
            "A rule is added when you use Allow always or Block on a device."
        );
    }
}
