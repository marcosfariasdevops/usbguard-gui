//! The Ports and Settings pages (`PortsPage.qml`, `SettingsPage.qml`). See [`super`] for how a group declares its
//! words.

use crate::text::{Entry, Message, Value, tr, trn};

fixed! {
    // the Ports page
    Ports => tr("@title", "Ports"),
    ShowAsTree => tr("@action:button", "Show as tree"),
    NewLayout => tr("@action:button", "New layout").asks(),
    DuplicateLayout => tr("@action:button", "Duplicate layout").asks(),
    RenameLayout => tr("@action:button", "Rename layout").asks(),
    DeleteLayout => tr("@action:button", "Delete layout").asks(),
    ResetAll => tr("@action:button", "Reset all to firmware"),
    Refresh => tr("@action:button", "Refresh"),
    Rename => tr("@action:button", "Rename"),
    Create => tr("@action:button", "Create"),
    NewLayoutHint => tr("@info", "The new layout starts with the ports where the firmware puts them."),
    RenameLayoutHint => tr("@info", "A name such as “Laptop alone” or “Laptop + dock”."),
    NoTemplate => tr("@info", "No template: the preset's other rules decide what this port lets in."),
    TemplateBlock => tr("@info", "Blocks every device in this port."),
    TemplateChanged => tr("@info", "This port's template rules were changed by hand."),
    Internal => tr("@label a port wired inside the computer", "Internal"),
    OnHub => tr("@label a port on a dock or another hub that can be unplugged", "On a hub"),
    Hidden => tr("@label a port the user hid from the outline", "Hidden"),
    Usb3 => tr("@label", "USB 3"),
    GoToPresets => tr("@action:button", "Go to presets"),
    Layout => tr("@label:listbox", "Layout"),
    AsTheFirmwareSays => tr("@item:inlistbox no port layout yet", "As the firmware says"),
    PortLayout => tr("@label", "Port layout"),
    NoPorts => tr("@info", "No USB ports were found"),
    NoPortsExplained => tr(
        "@info",
        "The computer shows no USB controller, or its list of ports could not be read.",
    ),
    ThisComputer => tr("@label the outline of the computer", "This computer"),
    OtherPorts => tr("@title the ports the outline cannot place", "Other ports"),
    NotPlaced => tr(
        "@info",
        "The computer's firmware does not say where its ports are, so they are listed here.",
    ),
    OnHubPorts => tr("@title", "Ports on a hub or dock"),
    // the template dialogs
    OnlyDevicesTitle => tr("@title:window", "Only devices I list"),
    WriteTemplate => tr("@action:button", "Write template"),
    OnlyDevicesExplained => tr(
        "@info",
        "The devices you tick are allowed in this port, each matched as Allow always matches it; every other device in this port is blocked. They need to be plugged in now, in any port.",
    ),
    OnlyKindTitle => tr("@title:window", "Only a kind of device"),
    OnlyKindExplained => tr(
        "@info",
        "A device is allowed in this port only when everything it is belongs to the kind; every other device in this port is blocked.",
    ),
    KindOfDevice => tr("@label", "Kind of device"),
    KeyboardWarning => tr(
        "@info",
        "A device that attacks the computer (BadUSB) shows up as a keyboard, so this lets it in through this port. Safer: Only Devices I List, with your own keyboard or mouse.",
    ),
    WriteAnyway => tr("@action:button", "Write anyway"),
    // the layout dialogs
    RenameLayoutTitle => tr("@title:window", "Rename layout"),
    DuplicateLayoutTitle => tr("@title:window", "Duplicate layout"),
    NewLayoutTitle => tr("@title:window", "New layout"),
    /// The accessible name of a name field, without the form label's colon.
    Name => tr("@info:accessible the name of a layout or a port", "Name"),
    LayoutExample => tr("@info:placeholder", "For example, Laptop + dock"),
    DeleteLayoutExplained => tr("@info", "Its corrections to the ports are lost. Nothing in USBGuard changes."),
    Delete => tr("@action:button", "Delete"),
    // the port dialog
    Port => tr("@title:window", "Port"),
    NameLabel => tr("@label:textbox", "Name"),
    PortExample => tr("@info:placeholder", "For example, left USB-C"),
    SideLabel => tr("@label:listbox", "Side"),
    /// The accessible name of the side list, without the form label's colon.
    Side => tr("@info:accessible the side of the computer a port is on", "Side"),
    NoFirmwareSide => tr("@item:inlistbox", "As the firmware says (none)"),
    PlaceAlong => tr("@label:chooser the buttons that move a port along its side", "Place along the side"),
    MoveLeft => tr("@action:button move a port along its side", "Move left"),
    MoveUp => tr("@action:button move a port along its side", "Move up"),
    MoveRight => tr("@action:button move a port along its side", "Move right"),
    MoveDown => tr("@action:button move a port along its side", "Move down"),
    HidePort => tr("@option:check", "Hide this port"),
    HidePortHint => tr(
        "@info:tooltip",
        "For a port inside the computer, such as the webcam's. A hidden port stays in the tree.",
    ),
    ResetPort => tr("@action:button", "Reset to Firmware"),
    RuleTemplate => tr("@title", "Rule template"),
    NoActivePreset => tr(
        "@info",
        "A template is written into the active preset, and there is none. Apply a preset first, or save the rules USBGuard has now as one.",
    ),
    TemplateStale => tr(
        "@info",
        "The computer names this port differently since the template was written, so the template no longer matches it.",
    ),
    Regenerate => tr("@action:button", "Regenerate"),
    BlockEverything => tr("@action:button", "Block everything"),
    OnlyDevices => tr("@action:button", "Only devices I list").asks(),
    OnlyKind => tr("@action:button", "Only a kind of device").asks(),
    RemoveTemplate => tr("@action:button", "Remove template"),
    Devices => tr("@title", "Devices"),
    NothingPlugged => tr("@info", "Nothing is plugged into this port."),
    Allow => tr("@action:button", "Allow"),
    Block => tr("@action:button", "Block"),
    AllowAlways => tr("@action:button", "Allow always").asks(),
    RulesForPort => tr("@title", "Rules for this port"),
    NoRule => tr(
        "@info",
        "No rule names this port. Rules that match a device in any port still apply to it.",
    ),
    // the Settings page
    Settings => tr("@title", "Settings"),
    Startup => tr("@label:group the options about starting the app", "Startup"),
    StartWithSession => tr("@option:check", "Start with the session"),
    StartMinimized => tr("@option:check", "Start minimized to the tray"),
    TrayNote => tr(
        "@info",
        "The tray icon and the notifications about blocked devices only work while the app runs. Opening the app from the menu always shows the window.",
    ),
    /// Start minimized to the tray where there is no tray, as on GNOME: the app starts with no window.
    StartInBackground => tr("@option:check", "Start in the background"),
    /// What running in the background means where there is no tray.
    BackgroundNote => tr(
        "@info",
        "The notifications about blocked devices only work while the app runs. Opening the app always shows the window.",
    ),
    ScreenLock => tr("@label:group the options about the lock screen", "Screen lock"),
    LockedWhileLocked => tr("@option:check", "Locked while the screen is locked"),
    LockUnavailable => tr(
        "@info why the option about the lock screen cannot be used",
        "This desktop does not tell the app when the screen is locked, so Locked while the screen is locked cannot follow it. A lock the app already holds stays until the screen locker is back or you turn this off.",
    ),
    LockHelperOld => tr(
        "@info why the option about the lock screen cannot be used",
        "The USBGuard GUI helper installed on this computer is too old to keep the lock for the screen. Update it to use Locked while the screen is locked.",
    ),
    LockNote => tr(
        "@info",
        "Every USB device plugged in while the screen is locked is blocked, and Paused ends. When you unlock, protection goes back to Protected and the devices blocked meanwhile are listed. A state you chose yourself is left as it is.",
    ),
}

/// The words of these pages made from values.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Page {
    /// A port template was written into the active preset, `preset` its name.
    TemplateWritten { preset: String },
    /// A port template was not written, `reason` why: a sentence.
    TemplateNotWritten { reason: Box<Message> },
    /// What is in a port: the `first` device's name and how many more (`count`).
    Contents { first: String, count: u64 },
    /// A port the user did not name, by the kernel's `names` for it (`1-2`, one each; joined as a rule writes them).
    PortNamed { names: Vec<String> },
    /// A duplicated layout starts with the corrections of the `layout` it copies.
    DuplicateLayoutHint { layout: String },
    /// A port template that allows `count` listed devices.
    TemplateDevices { count: u64 },
    /// A port template that allows one `kind` of device, as the list of kinds names it.
    TemplateKind { kind: String },
    /// A device that has no name.
    UnnamedDevice,
    /// What is in a port with nothing in it.
    Empty,
    /// A port layout the user did not name.
    UnnamedLayout,
    /// A port's accessible name: its `name`, what is in it (`contents`) and its `state`.
    PortAccessible {
        name: String,
        contents: String,
        state: String,
    },
    /// A port on the outline that the user named: its `name` and what is in it (`contents`).
    PortButton { name: String, contents: String },
    /// A port's tooltip: its `name` and its `state`.
    PortTooltip { name: String, state: String },
    /// The ports' corrections could not be saved, `detail` the reason, a clause.
    PortsNotSaved { detail: String },
    /// How many ports (`count`) are hidden from the outline.
    HiddenPorts { count: u64 },
    /// A USB controller in the tree, by where it is in the computer (`place`).
    Controller { place: String },
    /// The question before deleting the `layout`, by its name.
    DeleteLayout { layout: String },
    /// A device to tick in the template dialog: its name (`device`) and the `port` it is in.
    DeviceChoice { device: String, port: String },
    /// The side the firmware gives a port, as the first choice of the side list.
    FirmwareSide { side: String },
    /// Where a port template goes: first in the `preset`.
    WrittenFirst { preset: String },
    /// A device's accessible name: its `name` and its `state`.
    DeviceAccessible { name: String, state: Value },
    /// A rule that names the port: what it does (`target`) and the device or its text (`rule`).
    RuleLine { target: String, rule: String },
    /// The only keyboard or mouse that work, `names` shown one per line, which a reconnect at the lock screen would block.
    LockOut { names: Vec<String> },
}

impl Page {
    /// The words before translation, with their values.
    #[must_use]
    pub fn entry(&self) -> Entry {
        match self {
            Self::TemplateWritten { preset } => tr(
                "@info {preset} is a preset's name",
                "The template was written into “{preset}”. Apply the preset to make it work.",
            )
            .with("preset", preset.as_str()),
            Self::TemplateNotWritten { reason } => tr(
                "@info {reason} is the reason",
                "The template was not written: {reason}",
            )
            .with("reason", (**reason).clone()),
            Self::UnnamedDevice => tr("@item device without a name", "Unnamed device"),
            Self::Empty => tr("@label port state", "Empty"),
            Self::UnnamedLayout => tr(
                "@item a port layout the user did not name",
                "Unnamed layout",
            ),
            Self::Contents { first, count } => trn(
                "@label {first} is a device name, {count} how many more devices",
                "{first} and {count} more",
                "{first} and {count} more",
                *count,
            )
            .with("first", first.as_str()),
            Self::PortNamed { names } => tr(
                "@label {names} is the kernel's names for a USB port, such as 1-2",
                "Port {names}",
            )
            .with("names", names.join(", ")),
            Self::DuplicateLayoutHint { layout } => tr(
                "@info {layout} is a layout's name",
                "The new layout starts with the corrections of “{layout}”.",
            )
            .with("layout", layout.as_str()),
            Self::TemplateDevices { count } => trn(
                "@info {count} is a number of devices",
                "Allows {count} listed device in this port and blocks the rest.",
                "Allows {count} listed devices in this port and blocks the rest.",
                *count,
            ),
            Self::TemplateKind { kind } => tr(
                "@info {kind} is a kind of device, as the list of kinds names it",
                "Allows one kind of device in this port and blocks the rest: {kind}.",
            )
            .with("kind", kind.as_str()),
            Self::PortAccessible {
                name,
                contents,
                state,
            } => port_accessible(name, contents, state),
            Self::PortButton { name, contents } => port_button(name, contents),
            Self::PortTooltip { name, state } => port_tooltip(name, state),
            Self::PortsNotSaved { detail } => tr(
                "@info {detail} is the reason, a clause",
                "Changes to the ports last until the app quits: they could not be saved. {detail}",
            )
            .with("detail", detail.as_str()),
            Self::HiddenPorts { count } => trn(
                "@info {count} is a number of ports; Show as Tree is the action of this page",
                "{count} port is hidden. Show as Tree to see it.",
                "{count} ports are hidden. Show as Tree to see them.",
                *count,
            ),
            Self::Controller { place } => tr(
                "@info:heading {place} is where the USB controller is in the computer",
                "USB controller {place}",
            )
            .with("place", place.as_str()),
            Self::DeleteLayout { layout } => tr(
                "@title:window {layout} is a layout's name",
                "Delete “{layout}”?",
            )
            .with("layout", layout.as_str()),
            Self::DeviceChoice { device, port } => device_choice(device, port),
            Self::FirmwareSide { side } => tr(
                "@item:inlistbox {side} is the side the firmware gives",
                "As the firmware says ({side})",
            )
            .with("side", side.as_str()),
            Self::WrittenFirst { preset } => tr(
                "@info {preset} is a preset's name",
                "Written first in “{preset}”, so it decides before the preset's other rules. Nothing changes until the preset is applied.",
            )
            .with("preset", preset.as_str()),
            Self::DeviceAccessible { name, state } => device_accessible(name, state),
            Self::RuleLine { target, rule } => rule_line(target, rule),
            Self::LockOut { names } => tr(
                "@info {names} is a list of device names, one per line",
                "These are the only keyboard or mouse that work:\n{names}\nIf one reconnects while the screen is locked, as some do after suspend, it is blocked at the lock screen and you cannot type your password to unlock.",
            )
            .with("names", names.join("\n")),
        }
    }
}

fn port_accessible(name: &str, contents: &str, state: &str) -> Entry {
    tr(
        "@info:accessible a port: {name} its name, {contents} what is in it, {state} its state",
        "{name}: {contents}, {state}",
    )
    .with("name", name)
    .with("contents", contents)
    .with("state", state)
}

fn port_button(name: &str, contents: &str) -> Entry {
    tr(
        "@label {name} is the user's name for a port, {contents} what is in it",
        "{name}: {contents}",
    )
    .with("name", name)
    .with("contents", contents)
}

fn port_tooltip(name: &str, state: &str) -> Entry {
    tr(
        "@info:tooltip {name} is a port's name, {state} its state",
        "{name} · {state}",
    )
    .with("name", name)
    .with("state", state)
}

fn device_choice(device: &str, port: &str) -> Entry {
    tr(
        "@option:check {device} is a device name, {port} the port it is in",
        "{device} (port {port})",
    )
    .with("device", device)
    .with("port", port)
}

fn device_accessible(name: &str, state: &Value) -> Entry {
    tr(
        "@info:accessible a device: {name} its name, {state} its state",
        "{name}, {state}",
    )
    .with("name", name)
    .with("state", state.clone())
}

fn rule_line(target: &str, rule: &str) -> Entry {
    tr(
        "@info {target} is Allow, Block or Reject, {rule} the device or the rule's text",
        "{target}: {rule}",
    )
    .with("target", target)
    .with("rule", rule)
}

/// One message of each variant of [`Page`], and both forms of each plural.
#[cfg(all(test, feature = "catalog"))]
pub(super) fn samples() -> Vec<Message> {
    let text = |s: &str| s.to_owned();
    [
        Page::TemplateWritten {
            preset: text("Home"),
        },
        Page::TemplateNotWritten {
            reason: Box::new(Message::PresetGone),
        },
        Page::Contents {
            first: text("Keyboard"),
            count: 1,
        },
        Page::Contents {
            first: text("Keyboard"),
            count: 2,
        },
        Page::PortNamed {
            names: vec![text("1-2")],
        },
        Page::DuplicateLayoutHint {
            layout: text("Laptop alone"),
        },
        Page::TemplateDevices { count: 1 },
        Page::TemplateDevices { count: 3 },
        Page::TemplateKind {
            kind: text("Keyboard"),
        },
        Page::PortAccessible {
            name: text("Port 1-2"),
            contents: text("Empty"),
            state: text("Nothing in it"),
        },
        Page::PortButton {
            name: text("Left USB-C"),
            contents: text("Empty"),
        },
        Page::PortTooltip {
            name: text("Port 1-2"),
            state: text("Allowed"),
        },
        Page::PortsNotSaved {
            detail: text("Read-only file system"),
        },
        Page::HiddenPorts { count: 1 },
        Page::HiddenPorts { count: 2 },
        Page::Controller {
            place: text("0000:00:14.0"),
        },
        Page::DeleteLayout {
            layout: text("Laptop + dock"),
        },
        Page::DeviceChoice {
            device: text("Keyboard"),
            port: text("1-2"),
        },
        Page::FirmwareSide { side: text("Left") },
        Page::WrittenFirst {
            preset: text("Home"),
        },
        Page::DeviceAccessible {
            name: text("Keyboard"),
            state: Value::Plain(text("Allowed")),
        },
        Page::RuleLine {
            target: text("Allow"),
            rule: text("Keyboard"),
        },
        Page::LockOut {
            names: vec![text("Keyboard"), text("Mouse")],
        },
        Page::UnnamedDevice,
        Page::Empty,
        Page::UnnamedLayout,
    ]
    .into_iter()
    .map(|page| Message::Page(super::Page::PortsSettings(page)))
    .collect()
}

#[cfg(test)]
mod tests {
    use super::{super::Page as Group, Fixed, Page};
    use crate::text::{Message, Text, title_case};

    fn english(page: Page) -> String {
        Text::english()
            .show(&Message::Page(Group::PortsSettings(page)))
            .text
    }

    #[test]
    fn titles_and_buttons_read_in_title_case_as_before() {
        let cases = [
            (Fixed::ShowAsTree, "Show as Tree"),
            (Fixed::ResetAll, "Reset All to Firmware"),
            (Fixed::GoToPresets, "Go to Presets"),
            (Fixed::OtherPorts, "Other Ports"),
            (Fixed::OnHubPorts, "Ports on a Hub or Dock"),
            (Fixed::OnlyDevicesTitle, "Only Devices I List"),
            (Fixed::OnlyKindTitle, "Only a Kind of Device"),
            (Fixed::RulesForPort, "Rules for This Port"),
            (Fixed::ResetPort, "Reset to Firmware"),
            (Fixed::AllowAlways, "Allow Always"),
            (Fixed::WriteAnyway, "Write Anyway"),
        ];
        for (fixed, title) in cases {
            assert_eq!(title_case(fixed.entry().id), title, "{fixed:?}");
        }
    }

    #[test]
    fn counts_what_is_in_a_port_and_the_hidden_ports() {
        let contents = |count| {
            english(Page::Contents {
                first: "Keyboard".into(),
                count,
            })
        };
        assert_eq!(contents(1), "Keyboard and 1 more");
        assert_eq!(contents(3), "Keyboard and 3 more");
        assert_eq!(
            english(Page::HiddenPorts { count: 1 }),
            "1 port is hidden. Show as Tree to see it."
        );
        assert_eq!(
            english(Page::TemplateDevices { count: 2 }),
            "Allows 2 listed devices in this port and blocks the rest."
        );
    }
}
