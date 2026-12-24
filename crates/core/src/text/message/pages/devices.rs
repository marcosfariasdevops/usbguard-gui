//! The Devices, Rules and Activity pages. See [`super`] for how a group declares its words.

use crate::activity::Event;
use crate::devices::Group;
use crate::rule::Target;
use crate::rules_view::Reach;
use crate::text::{Entry, Message, RowText, Value, tr};

fixed! {
    // the Devices page
    DevicesTitle => tr("@title", "Devices"),
    /// A device that reports no name, on the Devices and Activity pages.
    UnnamedDevice => tr("@item a device that reports no name", "Unnamed device"),
    /// While a change waits for the password prompt, on the Devices and Rules pages.
    WaitingForPrompt => tr("@info", "Waiting for the password prompt…"),
    BlockAnyway => tr("@action:button", "Block anyway"),
    AlwaysTitle => tr("@title:window", "Allow always"),
    AlwaysButton => tr("@action:button", "Allow always"),
    OnlyThisPort => tr("@option:check", "Only in this port"),
    TwoPrompts => tr(
        "@info",
        "Two password prompts follow: one to add the rule and one to allow the device now.",
    ),
    BlockedGroup => tr("@title:group the blocked devices", "Blocked"),
    AllowedGroup => tr("@title:group the allowed devices", "Allowed"),
    NoDevices => tr("@info", "No USB devices are connected"),
    UnreadableDevice => tr("@item a device this app cannot read", "Unreadable device"),
    AnyOfModel => tr(
        "@info next to the Allow always button",
        "Allow always: any device of this model",
    ),
    Allow => tr("@action:button", "Allow"),
    Block => tr("@action:button", "Block"),
    /// Allow always on a device's row, which asks first.
    AllowAlways => tr("@action:button", "Allow always").asks(),
    // the Rules page
    RulesTitle => tr("@title", "Rules"),
    /// A rule that names no device, in a message about it.
    ThisRule => tr("@item a rule that names no device", "this rule"),
    DeleteAnyway => tr("@action:button", "Delete anyway"),
    RulesNotConnected => tr("@info", "The rules are shown while USBGuard is connected"),
    LoadingRules => tr("@info", "Loading the rules…"),
    NoRules => tr("@info", "There are no rules"),
    NoRulesExplained => tr(
        "@info",
        "A rule is added when you use Allow always or Block on a device.",
    ),
    RuleNotUnderstood => tr("@item a rule this app cannot read", "Rule not understood"),
    EveryDevice => tr("@item a rule that matches every device", "Every device"),
    MatchingDevices => tr("@item a rule that names no device", "Devices that match this rule"),
    UnderCondition => tr("@info the rule has an if clause", "Only under a condition"),
    RuleText => tr("@info:accessible the name of the rule's text", "Rule text"),
    ShowRuleText => tr("@action:button", "Show rule text"),
    HideRuleText => tr("@action:button", "Hide rule text"),
    Delete => tr("@action:button", "Delete"),
    // the Activity page
    ActivityTitle => tr("@title", "Activity"),
    /// The headings of the entries of today and of the day before; an older day is headed by its date.
    Today => tr("@title:group", "Today"),
    Yesterday => tr("@title:group", "Yesterday"),
    /// Clear on the page, which asks first.
    Clear => tr("@action:button", "Clear").asks(),
    ClearTooltip => tr("@info:tooltip", "Remove every entry from the activity"),
    ClearTitle => tr("@title:window", "Clear the activity?"),
    ClearText => tr("@info", "Every entry is removed. This cannot be undone."),
    ClearButton => tr("@action:button", "Clear"),
    NothingYet => tr("@info", "Nothing yet"),
    NothingYetExplained => tr(
        "@info",
        "The devices plugged in while the app runs, and what you choose for them, are listed here. The app records them with the window closed too, as long as it runs in the tray.",
    ),
}

/// The parts of a device's accessible name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceNamed {
    pub title: Value,
    pub kinds: Value,
    /// How it is connected; `None` when the daemon does not say.
    pub link: Option<Value>,
    pub port: String,
    pub state: Value,
}

/// The words of these pages made from values.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Page {
    /// The heading of a group of the devices list, with how many devices are in it.
    DeviceGroup { group: Group, count: u64 },
    /// A Block was cancelled: `device` is how a sentence names the device.
    NotBlocked { device: Box<RowText> },
    /// Allow always for a device without a serial number: its rule allows any device of the model.
    AlwaysAnyOfModel { device: String },
    /// Allow always only in the port `port`.
    AlwaysOnlyPort { device: String, port: String },
    /// Allow always in any port.
    AlwaysAnyPort { device: String },
    /// The accessible name of a device in the list: what heads its row (`title`), what it is (`kinds`), how it is
    /// connected when the daemon says (`link`), its `port` and its `state`; [`Message::device_accessible`] builds it
    /// from the row. Boxed, so that it does not make every message bigger.
    DeviceAccessible(Box<DeviceNamed>),
    /// The vendor and product from the USB ID database (`maker`) with the USB ID.
    MakerAndId { maker: String, id: String },
    /// A port, by its name.
    Port { port: String },
    /// What a rule does: its `target` (Allow, Block or Reject) and its `reach`, which devices.
    RuleDecision {
        target: Option<Target>,
        reach: Reach,
    },
    /// The accessible name of a rule: its `position` in the policy from 1, what heads its row (`title`) and what it does
    /// (`decision`); [`Message::rule_accessible`] builds it from the row.
    RuleAccessible {
        position: u64,
        title: Value,
        decision: Value,
    },
    /// The accessible name of an activity entry: what heads it (`title`), what happened (`event`) and its port and time
    /// (`details`); [`Message::activity_accessible`] builds it from the entry.
    ActivityAccessible {
        title: Value,
        event: Event,
        details: Value,
    },
}

impl Page {
    /// The words before translation, with their values.
    #[must_use]
    pub fn entry(&self) -> Entry {
        match self {
            Self::DeviceGroup { group, count } => tr(
                "@title:group {group} is Blocked or Allowed, {count} how many devices",
                "{group} ({count})",
            )
            .with(
                "group",
                Message::Fixed(super::Fixed::Devices(match group {
                    Group::Blocked => Fixed::BlockedGroup,
                    Group::Allowed => Fixed::AllowedGroup,
                })),
            )
            .with("count", count.to_string()),
            Self::NotBlocked { device } => tr(
                "@info {device} is a device name",
                "“{device}” was not blocked and stays allowed.",
            )
            .with("device", (**device).clone()),
            Self::AlwaysAnyOfModel { device } => tr(
                "@info {device} is a device name",
                "“{device}” has no serial number, so the rule allows any device of this model, in any port.",
            )
            .with("device", device.as_str()),
            Self::AlwaysOnlyPort { device, port } => tr(
                "@info {device} is a device name, {port} a port",
                "The rule allows “{device}” only in port {port}.",
            )
            .with("device", device.as_str())
            .with("port", port.as_str()),
            Self::AlwaysAnyPort { device } => tr(
                "@info {device} is a device name",
                "The rule allows “{device}” in any port.",
            )
            .with("device", device.as_str()),
            Self::DeviceAccessible(device) => device_accessible(device),
            Self::MakerAndId { maker, id } => tr(
                "@info {maker} is the vendor and product from the USB ID database, {id} the USB ID",
                "{maker} ({id})",
            )
            .with("maker", maker.as_str())
            .with("id", id.as_str()),
            Self::Port { port } => {
                tr("@info {port} is a port name", "Port {port}").with("port", port.as_str())
            }
            // nothing is known of the devices of a rule that could not be read: only what it is
            Self::RuleDecision {
                target,
                reach: Reach::Unknown,
            } => Message::rule_target(*target).entry(),
            Self::RuleDecision { target, reach } => tr(
                "@info {target} is Allow, Block or Reject, {reach} which devices",
                "{target} {reach}",
            )
            .with("target", Message::rule_target(*target))
            .with("reach", Message::RuleReach(*reach)),
            Self::RuleAccessible {
                position,
                title,
                decision,
            } => tr(
                "@info:accessible the name of a rule: {position} its position, {rule} the devices it is about, {decision} what it does",
                "Rule {position}, {rule}, {decision}",
            )
            .with("position", position.to_string())
            .with("rule", title.clone())
            .with("decision", decision.clone()),
            Self::ActivityAccessible {
                title,
                event,
                details,
            } => tr(
                "@info:accessible the name of an activity entry: {device} the device, {outcome} what happened, {details} its port and time",
                "{device}, {outcome}, {details}",
            )
            .with("device", title.clone())
            .with("outcome", Message::ActivityEvent(*event))
            .with("details", details.clone()),
        }
    }
}

/// The accessible name of a device in the list, without how it is connected when there is none to say.
fn device_accessible(device: &DeviceNamed) -> Entry {
    let entry = match &device.link {
        None => tr(
            "@info:accessible the name of a device: {name} its name, {kind} its kind, {port} its port, {state} its state",
            "{name}, {kind}, port {port}, {state}",
        ),
        Some(link) => tr(
            "@info:accessible the name of a device: {name} its name, {kind} its kind, {link} how it is connected, {port} its port, {state} its state",
            "{name}, {kind}, {link}, port {port}, {state}",
        )
        .with("link", link.clone()),
    };
    entry
        .with("name", device.title.clone())
        .with("kind", device.kinds.clone())
        .with("port", device.port.as_str())
        .with("state", device.state.clone())
}

/// One message of each variant of [`Page`], and each form of those with two.
#[cfg(all(test, feature = "catalog"))]
pub(super) fn samples() -> Vec<Message> {
    let device = |link: Option<&str>| {
        Page::DeviceAccessible(Box::new(DeviceNamed {
            title: "Keyboard".into(),
            kinds: "Keyboard".into(),
            link: link.map(Into::into),
            port: "1-2".into(),
            state: "Allowed".into(),
        }))
    };
    [
        Page::DeviceGroup {
            group: Group::Blocked,
            count: 2,
        },
        Page::NotBlocked {
            device: Box::new(RowText::Own("Keyboard".into())),
        },
        Page::AlwaysAnyOfModel {
            device: "Keyboard".into(),
        },
        Page::AlwaysOnlyPort {
            device: "Keyboard".into(),
            port: "1-2".into(),
        },
        Page::AlwaysAnyPort {
            device: "Keyboard".into(),
        },
        device(None),
        device(Some("Plugged into the computer")),
        Page::MakerAndId {
            maker: "Logitech USB Receiver".into(),
            id: "046d:c52b".into(),
        },
        Page::Port { port: "1-2".into() },
        Page::RuleDecision {
            target: Some(Target::Allow),
            reach: Reach::ThisUnit,
        },
        Page::RuleAccessible {
            position: 3,
            title: "Keyboard".into(),
            decision: "Allow this device".into(),
        },
        Page::ActivityAccessible {
            title: "Keyboard".into(),
            event: Event::Allow,
            details: "Port 1-2 · 12/3/26 10:00".into(),
        },
    ]
    .into_iter()
    .map(|page| Message::Page(super::Page::Devices(page)))
    .collect()
}

#[cfg(test)]
mod tests {
    use super::{super::Page as Group, DeviceNamed, Page};
    use crate::text::{Message, Text};

    fn english(page: Page) -> String {
        Text::english()
            .show(&Message::Page(Group::Devices(page)))
            .text
    }

    #[test]
    fn a_device_without_a_link_leaves_it_out() {
        let device = |link: Option<&str>| {
            english(Page::DeviceAccessible(Box::new(DeviceNamed {
                title: "Keyboard".into(),
                kinds: "Input".into(),
                link: link.map(Into::into),
                port: "1-2".into(),
                state: "Allowed".into(),
            })))
        };
        assert_eq!(device(None), "Keyboard, Input, port 1-2, Allowed");
        assert_eq!(
            device(Some("Built in")),
            "Keyboard, Input, Built in, port 1-2, Allowed"
        );
    }

    #[test]
    fn names_a_rule_by_its_position() {
        assert_eq!(
            english(Page::RuleAccessible {
                position: 2,
                title: "Every device".into(),
                decision: "Block every device".into(),
            }),
            "Rule 2, Every device, Block every device"
        );
    }
}
