//! The window (`Main.qml`: the drawer, the global actions, its dialogs, the About page's data), the banners every page
//! shows and the pieces every page uses (`CommandBox.qml`, `BroadRules.qml`). See [`super`] for how a group declares
//! its words.

use crate::text::{Entry, Message, Value, tr, trn};

fixed! {
    /// The app's name as the window's and a page's title.
    Title => tr("@title:window", "USBGuard GUI"),
    /// What the app does, on the About page.
    Description => tr("@info", "Review, allow and block USB devices"),
    /// The author's part, on the About page.
    Author => tr("@info:credit", "Author"),
    /// The page shown while the app checks how `USBGuard` is set up.
    Checking => tr("@info", "Checking USBGuard…"),
    // the drawer
    Devices => tr("@action:inmenu", "Devices"),
    Rules => tr("@action:inmenu", "Rules"),
    Presets => tr("@action:inmenu", "Presets"),
    Ports => tr("@action:inmenu", "Ports"),
    Activity => tr("@action:inmenu", "Activity"),
    Protected => tr("@action:inmenu protection state", "Protected"),
    /// Why Protected cannot be chosen.
    NoProtected => tr(
        "@info:tooltip",
        "USBGuard is set up to allow unknown devices, so there is no Protected state to turn back to",
    ),
    Locked => tr("@action:inmenu protection state", "Locked"),
    /// Paused, which asks for how long first.
    Paused => tr("@action:inmenu protection state", "Paused").asks(),
    Settings => tr("@action:inmenu", "Settings"),
    /// The settings, as GNOME names them: the menu item and the dialog's title.
    Preferences => tr("@action:inmenu the app's settings, as GNOME names them", "Preferences"),
    PreferencesTitle => tr("@title:window the app's settings, as GNOME names them", "Preferences"),
    /// The tooltip and accessible name of the button that opens the primary menu.
    MainMenu => tr("@info:tooltip", "Main menu"),
    About => tr("@action:inmenu", "About USBGuard GUI"),
    Quit => tr("@action:inmenu", "Quit"),
    // what changing the protection state from its menu or a banner gave
    NotChangedDenied => tr("@info", "Not changed: the password prompt was refused or cancelled."),
    NotChangedNotRunning => tr("@info", "Not changed: the USBGuard service is not running."),
    NotChangedBusy => tr("@info", "Not changed: another change is still running."),
    NotChangedNoHelper => tr("@info {why} is why, in words", "Not changed: {why}.")
        .with("why", Message::HelperMissing),
    // the dialogs
    LockedTitle => tr("@title:window", "Lock out the only keyboard or mouse?"),
    LockAnyway => tr("@action:button", "Lock anyway"),
    QuitTitle => tr("@title:window", "Quit USBGuard GUI?"),
    QuitButton => tr("@action:button", "Quit"),
    /// Closes a question without doing what it asks, where the toolkit has no button of its own for it.
    Cancel => tr("@action:button", "Cancel"),
    PauseTitle => tr("@title:window", "Pause USBGuard"),
    PauseButton => tr("@action:button", "Pause"),
    // the protection banner
    LockedBanner => tr(
        "@info",
        "Locked: every USB device plugged in from now on is blocked. Devices already connected keep working.",
    ),
    PausedBanner => tr(
        "@info",
        "Paused: devices that no rule matches are allowed when plugged in. Block rules still apply.",
    ),
    PausedNoHelper => tr(
        "@info",
        "Paused does not end when the screen locks: the USBGuard GUI helper is missing.",
    ),
    CustomBanner => tr(
        "@info",
        "Custom: USBGuard runs with settings this app did not make, so it is not shown as Protected.",
    ),
    /// Why there is no Protected to go back to, as a sentence of the Custom banner.
    CustomNoProtected => tr(
        "@info",
        "USBGuard is set up to allow unknown devices, so there is no Protected state to turn back to.",
    ),
    BackToProtected => tr("@action:button", "Back to Protected"),
    // the connection banner
    Connecting => tr("@info", "Connecting to USBGuard…"),
    NotRunning => tr("@info", "Not connected: the USBGuard service is not running."),
    NotInstalled => tr("@info", "Not connected: the USBGuard D-Bus service is not installed."),
    ReadsDenied => tr(
        "@info",
        "The system does not let you see USBGuard's devices and rules. An administrator has to allow reading them.",
    ),
    NoAnswer => tr("@info", "Not connected: USBGuard did not answer."),
    Retry => tr("@action:button", "Retry"),
    // a command to copy
    Command => tr("@info:accessible", "Command"),
    Copy => tr("@action:button", "Copy"),
    Copied => tr("@action:button the command was copied", "Copied"),
    CopyCommand => tr("@info:accessible the name of the button that copies the command", "Copy the command"),
    // broad rules
    BroadBare => tr("@info why a rule is broad", "Allows every device."),
    BroadInterfaceOnly => tr(
        "@info why a rule is broad",
        "Allows any device with this kind of interface, whoever made it.",
    ),
    BroadNoId => tr(
        "@info why a rule is broad",
        "Names neither a vendor nor a device, so it can fit many devices.",
    ),
    BroadCondition => tr(
        "@info why a rule is broad",
        "Depends on a condition that the preset does not show.",
    ),
    BroadUnappliable => tr("@info why a rule is broad", "USBGuard cannot apply a match or device rule."),
    BroadInPolicy => tr("@info a broad rule the policy has already", "Already in the policy."),
}

/// The words of the window, the banners and the shared pieces made from values.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Page {
    /// What Locked would stop: `names` the input devices.
    Locked { names: Vec<String> },
    /// The protection state was not changed: `detail` is the reason, a clause.
    NotChanged { detail: String },
    /// What Paused means: `left` how long it has left in words, or empty; `helper` whether the helper that ends it is
    /// there.
    PausedBanner { left: String, helper: bool },
    /// The version of `USBGuard` is not supported.
    NotSupported,
    /// Not connected: `detail` is the reason, a clause.
    NotConnected { detail: String },
    /// A command to copy, by what it is for.
    Command { label: String },
    /// The heading over the broad rules.
    BroadRules { count: u64 },
    /// The broad rules not listed.
    BroadRulesMore { count: u64 },
    /// Sentences, one after the other.
    Sentences { parts: Vec<Message> },
    /// A tooltip: what the control does, and `key` the shortcut that does the same, as the toolkit writes it.
    WithKey { hint: Box<Message>, key: String },
}

const fn fixed(fixed: Fixed) -> Message {
    Message::Fixed(super::Fixed::App(fixed))
}

/// Two sentences, one after the other.
fn then(first: Message, second: impl Into<Value>) -> Entry {
    tr(
        "@info {first} and {second} are sentences, one after the other",
        "{first} {second}",
    )
    .with("first", first)
    .with("second", second)
}

impl Page {
    /// The words before translation, with their values.
    #[must_use]
    pub fn entry(&self) -> Entry {
        match self {
            Self::Locked { names } => tr(
                "@info {names} is a list of device names, one per line",
                "Locked blocks every USB device as it is plugged in. The keyboards and mice connected now keep working, but these stop working when they are unplugged, go through a KVM switch, or reconnect after suspend, and no other keyboard or mouse is known to work:\n{names}",
            )
            .with("names", names.join("\n")),
            Self::NotChanged { detail } => tr(
                "@info {detail} is the reason, a clause",
                "Not changed: {detail}",
            )
            .with("detail", detail.as_str()),
            Self::PausedBanner { left, helper } => match (left.is_empty(), helper) {
                (true, true) => Fixed::PausedBanner.entry(),
                (false, true) => then(fixed(Fixed::PausedBanner), left.as_str()),
                (true, false) => then(fixed(Fixed::PausedBanner), fixed(Fixed::PausedNoHelper)),
                (false, false) => then(
                    Message::Page(super::Page::App(Self::PausedBanner {
                        left: left.clone(),
                        helper: true,
                    })),
                    fixed(Fixed::PausedNoHelper),
                ),
            },
            Self::NotSupported => tr(
                "@info",
                "Not connected: this version of USBGuard is not supported. This app needs USBGuard 1.1.2 or newer.",
            ),
            Self::NotConnected { detail } => tr(
                "@info {detail} is the reason, a clause",
                "Not connected: {detail}",
            )
            .with("detail", detail.as_str()),
            Self::Command { label } => tr(
                "@info:accessible {label} says what the command is for",
                "Command: {label}",
            )
            .with("label", label.as_str()),
            Self::BroadRules { count } => trn(
                "@info:heading {count} is a number of broad rules",
                "{count} broad rule",
                "{count} broad rules",
                *count,
            ),
            Self::Sentences { parts } => match parts.as_slice() {
                [] => Message::Facts(Vec::new()).entry(),
                [only] => only.entry(),
                [first, rest @ ..] => then(
                    first.clone(),
                    Message::Page(super::Page::App(Self::Sentences {
                        parts: rest.to_vec(),
                    })),
                ),
            },
            Self::WithKey { hint, key } => tr(
                "@info:tooltip {hint} says what it does, {key} is a keyboard shortcut",
                "{hint} ({key})",
            )
            .with("hint", (**hint).clone())
            .with("key", key.as_str()),
            Self::BroadRulesMore { count } => trn(
                "@info {count} is a number of rules not listed",
                "and {count} more broad rule",
                "and {count} more broad rules",
                *count,
            ),
        }
    }
}

/// One message of each variant of [`Page`], and each form of the Paused banner.
#[cfg(all(test, feature = "catalog"))]
pub(super) fn samples() -> Vec<Message> {
    let page = |page| Message::Page(super::Page::App(page));
    let mut all: Vec<Message> = [(false, true), (false, false), (true, true), (true, false)]
        .into_iter()
        .map(|(empty, helper)| {
            page(Page::PausedBanner {
                left: if empty {
                    String::new()
                } else {
                    "12 minutes left".into()
                },
                helper,
            })
        })
        .collect();
    all.extend(
        [
            Page::Locked {
                names: vec!["Keyboard".into(), "Mouse".into()],
            },
            Page::NotChanged {
                detail: "No such file".into(),
            },
            Page::NotSupported,
            Page::NotConnected {
                detail: "Timeout".into(),
            },
            Page::Command {
                label: "Install it".into(),
            },
            Page::BroadRules { count: 1 },
            Page::BroadRules { count: 3 },
            Page::BroadRulesMore { count: 2 },
            Page::WithKey {
                hint: Box::new(fixed(Fixed::MainMenu)),
                key: "Ctrl+S".into(),
            },
            Page::Sentences { parts: vec![] },
            Page::Sentences {
                parts: vec![fixed(Fixed::BroadBare)],
            },
            Page::Sentences {
                parts: vec![fixed(Fixed::BroadBare), fixed(Fixed::BroadNoId)],
            },
        ]
        .into_iter()
        .map(page),
    );
    all
}

#[cfg(test)]
mod tests {
    use super::{super::Page as Group, Page};
    use crate::text::{Message, Text};

    fn english(page: Page) -> String {
        Text::english().show(&Message::Page(Group::App(page))).text
    }

    #[test]
    fn the_paused_banner_reads_as_its_parts_in_a_row() {
        let base = "Paused: devices that no rule matches are allowed when plugged in. Block rules still apply.";
        let helper =
            "Paused does not end when the screen locks: the USBGuard GUI helper is missing.";
        let banner = |left: &str, helper| {
            english(Page::PausedBanner {
                left: left.into(),
                helper,
            })
        };
        assert_eq!(banner("", true), base);
        assert_eq!(
            banner("5 minutes left", true),
            format!("{base} 5 minutes left")
        );
        assert_eq!(banner("", false), format!("{base} {helper}"));
        assert_eq!(
            banner("5 minutes left", false),
            format!("{base} 5 minutes left {helper}")
        );
    }

    #[test]
    fn counts_the_broad_rules() {
        assert_eq!(english(Page::BroadRules { count: 1 }), "1 broad rule");
        assert_eq!(
            english(Page::BroadRulesMore { count: 4 }),
            "and 4 more broad rules"
        );
    }
}
