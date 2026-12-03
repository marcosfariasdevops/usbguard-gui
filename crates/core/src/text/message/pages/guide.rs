//! The first-run and setup pages: generating a policy (`GeneratePolicyPage.qml`), the guide pages for a `USBGuard`
//! that is not installed, not running, incompatible or does not let the user read it (`GuidePage.qml` and the pages
//! made from it), and an interrupted change (`InterruptedChangePage.qml`). See [`super`] for how a group declares its
//! words.

use crate::text::{Entry, Message, Value, tr, trn};

fixed! {
    // generating a policy
    /// The title of the page that makes the first policy.
    SetUpTitle => tr("@title", "Set up USBGuard"),
    /// Write the rules, which asks to confirm first.
    ApplyRules => tr("@action:button", "Apply rules").asks(),
    NotNow => tr("@action:button", "Not now"),
    /// A device that reports no name.
    UnnamedDevice => tr("@item device without a name", "Unnamed device"),
    WaitingForPrompt => tr("@info", "Waiting for the password prompt…"),
    WriteTitle => tr("@title:window", "Write these rules?"),
    WriteRules => tr("@action:button", "Write rules"),
    /// What the password prompt calls writing the first policy.
    GenerateChange => tr(
        "@label the name of a change in the password prompt",
        "the rules for the devices you chose",
    ),
    GenerateIntro => tr(
        "@info",
        "USBGuard is running and has no rules yet, so it blocks every USB device. Choose the devices to allow. A device you leave unticked gets no rule and stays blocked until you allow it.",
    ),
    GenerateUnticked => tr(
        "@info",
        "Devices in a port you can plug into, and storage devices, are not ticked: tick only what you trust. A USB keyboard or mouse counts too, so tick the ones you use.",
    ),
    /// What is called out about a device in the list.
    CallOutAlways => tr("@info", "Part of the computer's own USB controller: always allowed"),
    CallOutExternalStorage => tr("@info", "External storage device: it can hold files"),
    CallOutStorage => tr("@info", "Storage device: it can hold files"),
    CallOutExternal => tr("@info", "External device: in a port you can plug into"),
    RulesToWrite => tr("@title:group", "Rules to write"),
    /// The accessible name of the text of the rules to write.
    RulesToWriteText => tr("@info:accessible", "Rules to write"),
    // USBGuard is not installed
    InstallTitle => tr("@title", "Install USBGuard"),
    NotInstalled => tr("@info", "USBGuard is not installed"),
    NotInstalledText => tr(
        "@info {package} is the name of the package of the D-Bus service",
        "This app needs the USBGuard service and its D-Bus service ({package}), version 1.1.2 or newer. Install them with your distribution's package manager, in a terminal on this computer, then press Retry. On Fedora and Arch Linux installing starts nothing, and this app helps you set up the policy before USBGuard is started. On Debian and Ubuntu installing writes a policy from the devices connected at that moment and starts USBGuard right away.",
    )
    .with("package", "usbguard-dbus"),
    Fedora => tr("@label distribution", "Fedora"),
    DebianUbuntu => tr("@label distribution", "Debian and Ubuntu"),
    Arch => tr("@label distribution", "Arch Linux"),
    // USBGuard is not running
    StartTitle => tr("@title", "Start USBGuard"),
    NotRunning => tr("@info", "USBGuard is not running"),
    NotRunningText => tr(
        "@info {file} is the path of the file of the rules",
        "USBGuard blocks every USB device that no rule allows, the keyboard you are typing on included, so it must not be started before it has rules. This command makes the rules from the devices that are connected now, only if {file} has none (rules already there are left alone), and then enables and starts USBGuard. Run it in a terminal; it asks for your password. It allows every device that is connected now, so unplug any you do not trust first. This app cannot make the rules itself, because listing devices needs USBGuard to be running.",
    )
    .with("file", "/etc/usbguard/rules.conf"),
    CreateThenStart => tr("@label", "Create the rules, then start USBGuard"),
    WhenDone => tr(
        "@info",
        "When it is done, press Retry. If USBGuard does not start, these commands show why:",
    ),
    // USBGuard is not a version this app supports
    UpdateTitle => tr("@title", "Update USBGuard"),
    Incompatible => tr("@info", "This version of USBGuard is not supported"),
    /// Why, when the service did not say what is missing.
    IncompatibleText => tr(
        "@info",
        "This app needs USBGuard 1.1.2 or newer. Update USBGuard with your distribution's package manager, then press Retry.",
    ),
    ShowVersion => tr("@label", "Show the installed version"),
    // the system does not let the user read USBGuard
    AllowReadingTitle => tr("@title", "Allow reading USBGuard"),
    ReadsDenied => tr("@info", "The system does not let you see USBGuard's devices and rules"),
    ReadsDeniedText => tr(
        "@info",
        "USBGuard is running, but the system's authorization service (polkit) refuses this session to read its devices and rules. Some distributions ask an administrator for that, which cannot work in the background; a session that is not at the computer itself (for example over SSH) is refused too. This rule gives the reading back to a user who is logged in at the computer, and nothing more: every change still asks for your password. Run it in a terminal, then press Retry.",
    ),
    AllowReading => tr("@label", "Allow reading for the user at the computer"),
    // an interrupted change
    UnfinishedTitle => tr("@title", "Unfinished change"),
    /// What the password prompt calls putting the old rules back.
    RestoreChange => tr(
        "@label the name of a change in the password prompt",
        "the rules from before the unfinished change",
    ),
    /// What the password prompt calls finishing the change.
    FinishChange => tr(
        "@label the name of a change in the password prompt",
        "the rules of the unfinished change",
    ),
    Working => tr("@info", "Working… a password prompt may be waiting."),
    ContinueAnyway => tr("@action:button", "Continue anyway"),
    Unreadable => tr("@info", "The record of an unfinished change cannot be read"),
    NotFinished => tr("@info", "An earlier change to the rules was not finished"),
    /// Where the change stopped: the rules are still the old ones.
    StillOld => tr(
        "@info",
        "The rules in USBGuard are still the ones from before the change. Choose what to do with the rest of it.",
    ),
    /// Where the change stopped: the rules are the new ones.
    AtTarget => tr(
        "@info",
        "The rules in USBGuard are the ones the change was going to make. Some devices may still be blocked. Choose what to do with the rest of it.",
    ),
    /// Where the change stopped: some of it was written.
    Mixed => tr(
        "@info",
        "Some of the change was written: the rules in USBGuard are a mix of before and after. Choose what to do with the rest of it.",
    ),
    PutBack => tr("@title:group", "Put the old rules back"),
    RestoreButton => tr("@action:button", "Restore the old rules"),
    Finish => tr("@title:group", "Finish the change"),
    FinishButton => tr("@action:button", "Finish the change"),
}

/// The words of these pages made from values.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Page {
    /// Asks to confirm writing the first policy: `rules` rules, written with `prompts` password prompts.
    WriteConfirm { rules: u64, prompts: u64 },
    /// Under the rules to write: `rules` rules, written with `prompts` password prompts.
    RulesToWrite { rules: u64, prompts: u64 },
    /// The accessible name of a device to allow: its name, kind and port, and what is called out about it, or empty.
    Device {
        name: String,
        kind: String,
        port: String,
        call_out: String,
    },
    /// A device's vendor and product (`maker`) and its USB ID.
    Maker { maker: String, id: String },
    /// A device's kind and port.
    KindPort { kind: String, port: String },
    /// This version of `USBGuard` is not supported: `detail` is what is missing, in English.
    Incompatible { detail: String },
    /// Put back the `rules` old rules, with `prompts` password prompts.
    Restore { rules: u64, prompts: u64 },
    /// Finish the change that writes `rules` rules, with `prompts` password prompts.
    Finish { rules: u64, prompts: u64 },
    /// Part of [`Self::WriteConfirm`]: how many rules are written.
    RulesWillBeWritten { count: u64 },
    /// Part of [`Self::WriteConfirm`]: how many password prompts follow.
    PromptsFollow { count: u64 },
    /// Part of [`Self::RulesToWrite`]: how many rules there are.
    Rules { count: u64 },
    /// Part of [`Self::RulesToWrite`]: how many password prompts writing them takes.
    WritingPrompts { count: u64 },
    /// Part of [`Self::Restore`]: how many rules come back.
    RestoreRules { count: u64 },
    /// Part of [`Self::Finish`]: how many rules are written.
    FinishRules { count: u64 },
    /// Part of [`Self::Restore`] and [`Self::Finish`]: how many password prompts it takes.
    Prompts { count: u64 },
}

const fn part(page: Page) -> Message {
    Message::Page(super::Page::Guide(page))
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
            Self::WriteConfirm { rules, prompts } => tr(
                "@info {rules} says how many rules are written, {prompts} how many password prompts follow",
                "{rules} {prompts} The devices that are ticked are allowed now. The others get no rule and stay blocked.",
            )
            .with("rules", part(Self::RulesWillBeWritten { count: *rules }))
            .with("prompts", part(Self::PromptsFollow { count: *prompts })),
            Self::RulesToWrite { rules, prompts } => then(
                part(Self::Rules { count: *rules }),
                part(Self::WritingPrompts { count: *prompts }),
            ),
            Self::Device {
                name,
                kind,
                port,
                call_out,
            } if call_out.is_empty() => tr(
                "@info accessible name of a device to allow: {name} its name, {kind} its kind, {port} its port",
                "{name}, {kind}, port {port}",
            )
            .with("name", name.as_str())
            .with("kind", kind.as_str())
            .with("port", port.as_str()),
            Self::Device {
                name,
                kind,
                port,
                call_out,
            } => tr(
                "@info accessible name of a device to allow: {name} its name, {kind} its kind, {port} its port, {call_out} what is called out about it",
                "{name}, {kind}, port {port}, {call_out}",
            )
            .with("name", name.as_str())
            .with("kind", kind.as_str())
            .with("port", port.as_str())
            .with("call_out", call_out.as_str()),
            Self::Maker { maker, id } => tr(
                "@info {maker} is the vendor and product from the USB ID database, {id} the USB ID",
                "{maker} ({id})",
            )
            .with("maker", maker.as_str())
            .with("id", id.as_str()),
            Self::KindPort { kind, port } => tr(
                "@info {kind} is the kind of device, {port} the port",
                "{kind} · port {port}",
            )
            .with("kind", kind.as_str())
            .with("port", port.as_str()),
            Self::Incompatible { detail } => tr(
                "@info {detail} is what is missing, in English",
                "This app needs USBGuard 1.1.2 or newer. The service answers, but {detail}. Update USBGuard with your distribution's package manager, then press Retry.",
            )
            .with("detail", detail.as_str()),
            Self::Restore { rules, prompts } => then(
                part(Self::RestoreRules { count: *rules }),
                part(Self::Prompts { count: *prompts }),
            ),
            Self::Finish { rules, prompts } => then(
                part(Self::FinishRules { count: *rules }),
                part(Self::Prompts { count: *prompts }),
            ),
            Self::RulesWillBeWritten { count } => rules_will_be_written(*count),
            Self::PromptsFollow { count } => prompts_follow(*count),
            Self::Rules { count } => rules(*count),
            Self::WritingPrompts { count } => writing_prompts(*count),
            Self::RestoreRules { count } => restore_rules(*count),
            Self::FinishRules { count } => finish_rules(*count),
            Self::Prompts { count } => prompts(*count),
        }
    }
}

/// The sentences that count, the parts of the ones above.
fn rules_will_be_written(count: u64) -> Entry {
    trn(
        "@info {count} is a number of rules",
        "{count} rule will be written.",
        "{count} rules will be written.",
        count,
    )
}

fn prompts_follow(count: u64) -> Entry {
    trn(
        "@info {count} is how many password prompts follow",
        "You will be asked for your password once.",
        "You will be asked for your password {count} times.",
        count,
    )
}

fn rules(count: u64) -> Entry {
    trn(
        "@info {count} is a number of rules",
        "{count} rule.",
        "{count} rules.",
        count,
    )
}

fn writing_prompts(count: u64) -> Entry {
    trn(
        "@info {count} is how many password prompts writing the rules takes",
        "Writing them asks for your password once.",
        "Writing them asks for your password {count} times.",
        count,
    )
}

fn restore_rules(count: u64) -> Entry {
    trn(
        "@info {count} is how many rules come back",
        "Go back to the {count} rule USBGuard had before the change.",
        "Go back to the {count} rules USBGuard had before the change.",
        count,
    )
}

fn finish_rules(count: u64) -> Entry {
    trn(
        "@info {count} is how many rules the change writes",
        "Make the rules the {count} rule the change was going to write, and allow its devices.",
        "Make the rules the {count} rules the change was going to write, and allow its devices.",
        count,
    )
}

fn prompts(count: u64) -> Entry {
    trn(
        "@info {count} is how many password prompts it takes",
        "This asks for your password once.",
        "This asks for your password {count} times.",
        count,
    )
}

/// One message of each variant of [`Page`], with a singular and a plural where it counts.
#[cfg(all(test, feature = "catalog"))]
pub(super) fn samples() -> Vec<Message> {
    let device = |call_out: &str| Page::Device {
        name: "Keyboard".into(),
        kind: "Keyboard".into(),
        port: "1-2".into(),
        call_out: call_out.into(),
    };
    [
        Page::WriteConfirm {
            rules: 1,
            prompts: 1,
        },
        Page::WriteConfirm {
            rules: 3,
            prompts: 2,
        },
        Page::RulesToWrite {
            rules: 4,
            prompts: 1,
        },
        device(""),
        device("Storage device: it can hold files"),
        Page::Maker {
            maker: "Logitech USB Receiver".into(),
            id: "046d:c52b".into(),
        },
        Page::KindPort {
            kind: "Keyboard".into(),
            port: "1-2".into(),
        },
        Page::Incompatible {
            detail: "it has no DevicePolicyChanged signal".into(),
        },
        Page::Restore {
            rules: 1,
            prompts: 2,
        },
        Page::Finish {
            rules: 2,
            prompts: 1,
        },
    ]
    .into_iter()
    .map(part)
    .collect()
}

#[cfg(test)]
mod tests {
    use super::{Fixed, Page, part};
    use crate::text::{Message, Text};

    fn english(page: Page) -> String {
        Text::english().show(&part(page)).text
    }

    #[test]
    fn counts_the_rules_and_the_password_prompts_apart() {
        assert_eq!(
            english(Page::WriteConfirm {
                rules: 1,
                prompts: 1
            }),
            "1 rule will be written. You will be asked for your password once. The devices that are ticked are allowed now. The others get no rule and stay blocked."
        );
        assert_eq!(
            english(Page::RulesToWrite {
                rules: 3,
                prompts: 2
            }),
            "3 rules. Writing them asks for your password 2 times."
        );
        assert_eq!(
            english(Page::Restore {
                rules: 5,
                prompts: 1
            }),
            "Go back to the 5 rules USBGuard had before the change. This asks for your password once."
        );
        assert_eq!(
            english(Page::Finish {
                rules: 1,
                prompts: 3
            }),
            "Make the rules the 1 rule the change was going to write, and allow its devices. This asks for your password 3 times."
        );
    }

    #[test]
    fn names_the_package_and_the_file_as_they_are() {
        let fixed = |fixed| {
            Text::english()
                .show(&Message::Fixed(super::super::Fixed::Guide(fixed)))
                .text
        };
        assert!(
            fixed(Fixed::NotInstalledText)
                .contains("its D-Bus service (usbguard-dbus), version 1.1.2 or newer.")
        );
        assert!(
            fixed(Fixed::NotRunningText)
                .contains("only if /etc/usbguard/rules.conf has none (rules already there")
        );
    }

    #[test]
    fn names_a_device_with_what_is_called_out_only_when_there_is_something() {
        let device = |call_out: &str| {
            english(Page::Device {
                name: "Stick".into(),
                kind: "Storage".into(),
                port: "2-1".into(),
                call_out: call_out.into(),
            })
        };
        assert_eq!(device(""), "Stick, Storage, port 2-1");
        assert_eq!(
            device("Storage device: it can hold files"),
            "Stick, Storage, port 2-1, Storage device: it can hold files"
        );
    }
}
