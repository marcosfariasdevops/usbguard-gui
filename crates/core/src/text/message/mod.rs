//! Every message of the shared code: its context, its English and the values it is filled with. The words are the
//! glossary's (`docs/glossary.md`); `scripts/i18n/extract.sh` reads them from the calls of [`tr`] and [`trn`] here.

mod lockout;
mod names;
mod outcomes;
mod presets;

use super::{Entry, Value, tr};
use crate::activity::Event;
use crate::daemon::DeviceTarget;
use crate::devices::Kind;
use crate::ports::templates::Kind as PortKind;
use crate::ports::{Side, Status};
use crate::protection::Protection;
use crate::rule::Target;
use crate::rules_view::Reach;
use crate::store::Problem;
use outcomes::AppFile;

/// What a frontend shows, by a typed id: a variant per message, its values as fields.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Message {
    /// What goes between two items of a list in running text.
    ListSeparator,
    /// A form label with the colon after it, which an adapter adds where its guidelines put one.
    LabelColon { label: String },
    /// The kind of a device, as the lists and the notifications name it.
    DeviceKind(Kind),
    /// A device's main kind and the other kinds it also is.
    DeviceKinds { kind: Kind, also: Vec<Kind> },
    /// A kind of device a port can be kept for, in the list a port template picks from.
    PortKind(PortKind),
    // Names of things: device and protection states, how a device is connected, rule targets and reach, port sides and status, activity events.
    /// The state of a device: Allowed, Blocked or Rejected.
    DeviceState(DeviceTarget),
    /// A device the daemon does not list, in a port.
    DeviceUnlisted,
    /// Whether what is in a port is allowed, taken together.
    PortStatus(Status),
    /// A side of the computer a port is on.
    PortSide(Side),
    /// A device that is part of the computer.
    LinkBuiltIn,
    /// A device in a port of the computer itself.
    LinkComputer,
    /// A device in a port of a hub or a dock; `hub` is the hub's name, empty when it is not known.
    LinkHub { hub: String },
    /// What a rule does with a matching device.
    RuleTarget(Target),
    /// A rule this app cannot read.
    RuleUnreadable,
    /// Which devices a rule matches.
    RuleReach(Reach),
    /// What happened, as the activity lists it.
    ActivityEvent(Event),
    /// The protection state's name; `left` is how long Paused has left, or empty.
    ProtectionName {
        protection: Protection,
        left: String,
    },
    /// What the protection state means, in a tooltip; `left` is how long Paused has left, or empty.
    ProtectionHint {
        protection: Protection,
        left: String,
    },
    /// Protection could not be turned back on.
    ProtectionFailed,
    /// The app is not connected to the `USBGuard` service.
    ProtectionNotConnected,
    /// What not being connected means, in a tooltip.
    ProtectionNotConnectedHint,
    // (names: variants above this line)

    // The lock-out warnings: what blocking or removing something would leave without a keyboard or mouse.
    /// The title of the question before blocking a device that may be the last keyboard or mouse.
    LockoutBlockTitle(crate::guard::Certainty),
    /// Why blocking a device is risky.
    LockoutBlockWhy {
        certainty: crate::guard::Certainty,
        device: String,
    },
    /// The question before blocking: why, and the devices that would stop working.
    LockoutBlock {
        certainty: crate::guard::Certainty,
        device: String,
        names: Vec<String>,
    },
    /// The title of the question before deleting the rule of a device that may be the last keyboard or mouse.
    LockoutDeleteTitle(crate::guard::Certainty),
    /// Why deleting a device's rule is risky.
    LockoutDeleteWhy {
        certainty: crate::guard::Certainty,
        device: String,
    },
    /// The question before deleting a rule: why, and the devices that would stop working.
    LockoutDelete {
        certainty: crate::guard::Certainty,
        device: String,
        names: Vec<String>,
    },
    /// The title of the question before a change to a preset's rule that leaves no keyboard or mouse.
    LockoutChangeTitle(lockout::RuleChange),
    /// The question before a change to the rule for a device in a preset.
    LockoutChange { device: String, names: Vec<String> },
    /// The title of the question before saving the text of a preset that leaves no keyboard or mouse.
    LockoutPresetTextTitle,
    /// The question before saving the text of a preset.
    LockoutPresetText { names: Vec<String> },
    /// The title of the question before writing a port template that leaves no keyboard or mouse.
    LockoutTemplateTitle,
    /// The question before writing a port template.
    LockoutTemplate { names: Vec<String> },
    /// The title of the question before settling an interrupted change that leaves no keyboard or mouse.
    LockoutSettleTitle { restore: bool },
    /// The question before settling an interrupted change.
    LockoutSettle { names: Vec<String> },
    /// The short warning on the way out of an interrupted change.
    LockoutNextRestart,
    /// The warning in the review before applying a preset.
    LockoutApply { names: Vec<String> },
    /// The warning in the first-run review of the rules to write.
    LockoutGenerate { names: Vec<String> },
    // (lockout: variants above this line)

    // Errors and outcomes of the presets: applying, saving, importing, exporting, the store, damaged files, the rule editor.
    // (presets: variants above this line)

    // Errors and outcomes of the devices, the rules, the first run and the settings, state and activity files.
    /// What a device without a name is called in a sentence.
    DeviceWithoutName,
    /// What a rule that names no device is called in a sentence.
    RuleWithoutName,
    /// Allow always wrote its rule, but the password prompt for allowing the device now was refused.
    DeviceRuleAddedNotAllowed { device: String },
    /// The password prompt for a change to a device was refused or cancelled.
    DeviceDenied { device: String },
    /// A device was not changed because `USBGuard` is not running.
    DeviceNotRunning { device: String },
    /// A device is no longer connected.
    DeviceGone { device: String },
    /// A device was allowed, but an earlier rule still blocks it when it is plugged in again.
    DeviceShadowed { device: String },
    /// A device was not changed, for the reason the system gives.
    DeviceFailed { device: String, detail: String },
    /// The password prompt for deleting a rule was refused or cancelled.
    RuleDenied { rule: String },
    /// A rule was not deleted because `USBGuard` is not running.
    RuleNotRunning { rule: String },
    /// A rule was not deleted because the rules changed while the list was open.
    RuleChanged { rule: String },
    /// A rule was not deleted, for the reason the system gives.
    RuleFailed { rule: String, detail: String },
    /// The system refused to list the rules.
    RulesNotListedDenied,
    /// The rules could not be listed, for the reason the system gives.
    RulesNotListed { detail: String },
    /// The system refused to list the USB devices of the first run.
    DevicesNotListedDenied,
    /// The `USBGuard` service is not running.
    ServiceNotRunning,
    /// The USB devices of the first run could not be listed, for the reason the system gives.
    DevicesNotListed { detail: String },
    /// The first-run rules were not written: no keyboard or mouse would work after the next restart.
    WriteLockedOut { names: String },
    /// The first-run rules were not written: no device is chosen.
    WriteNothingChosen,
    /// The password prompt for the first-run rules was refused or cancelled.
    WriteDenied,
    /// The service stopped while the first-run rules were being written.
    WriteServiceStopped,
    /// The first-run rules were not written, for the reason the system gives.
    WriteFailed { detail: String },
    /// The password prompt for settling an unfinished change was refused or cancelled.
    SettleDenied,
    /// An unfinished change is still unfinished, for the reason the system gives.
    SettleFailed { detail: String },
    /// The record of an unfinished change cannot be read, with the system's text naming the file.
    JournalUnreadable { detail: String },
    /// Why a file of the app is not used, and what that means for it.
    FileProblem {
        file: AppFile,
        problem: Problem,
        path: String,
    },
    // (outcomes: variants above this line)
}

impl Message {
    /// The message's words before translation, with its values.
    #[must_use]
    pub fn entry(&self) -> Entry {
        match self {
            Self::ListSeparator => tr(
                "@info what separates the items of a list in running text",
                ", ",
            ),
            Self::LabelColon { label } => tr(
                "@label:textbox {label} is the label of a field, followed by its colon",
                "{label}:",
            )
            .with("label", label.as_str()),
            Self::DeviceKind(kind) => kind_name(*kind),
            Self::DeviceKinds { kind, also } if also.is_empty() => kind_name(*kind),
            Self::DeviceKinds { kind, also } => tr(
                "@info {kind} is the kind of device, {also} a list of more kinds",
                "{kind}, also {also}",
            )
            .with("kind", Self::DeviceKind(*kind))
            .with(
                "also",
                Value::List(also.iter().copied().map(Self::DeviceKind).collect()),
            ),
            Self::PortKind(kind) => port_kind_name(*kind),
            // names
            Self::DeviceState(state) => names::device_state(*state),
            Self::DeviceUnlisted => names::device_unlisted(),
            Self::PortStatus(status) => names::port_status(*status),
            Self::PortSide(side) => names::port_side(*side),
            Self::LinkBuiltIn => names::link_built_in(),
            Self::LinkComputer => names::link_computer(),
            Self::LinkHub { hub } => names::link_hub(hub),
            Self::RuleTarget(target) => names::rule_target(*target),
            Self::RuleUnreadable => names::rule_unreadable(),
            Self::RuleReach(reach) => names::rule_reach(*reach),
            Self::ActivityEvent(event) => names::activity_event(*event),
            Self::ProtectionName { protection, left } => names::protection_name(*protection, left),
            Self::ProtectionHint { protection, left } => names::protection_hint(*protection, left),
            Self::ProtectionFailed => names::protection_failed(),
            Self::ProtectionNotConnected => names::protection_not_connected(),
            Self::ProtectionNotConnectedHint => names::protection_not_connected_hint(),
            // (names: arms above this line)

            // lockout
            Self::LockoutBlockTitle(certainty) => lockout::block_title(*certainty),
            Self::LockoutBlockWhy { certainty, device } => lockout::block_why(*certainty, device),
            Self::LockoutBlock {
                certainty,
                device,
                names,
            } => lockout::block(
                Self::LockoutBlockWhy {
                    certainty: *certainty,
                    device: device.clone(),
                },
                names,
            ),
            Self::LockoutDeleteTitle(certainty) => lockout::delete_title(*certainty),
            Self::LockoutDeleteWhy { certainty, device } => lockout::delete_why(*certainty, device),
            Self::LockoutDelete {
                certainty,
                device,
                names,
            } => lockout::delete(
                Self::LockoutDeleteWhy {
                    certainty: *certainty,
                    device: device.clone(),
                },
                names,
            ),
            Self::LockoutChangeTitle(change) => lockout::change_title(*change),
            Self::LockoutChange { device, names } => lockout::change(device, names),
            Self::LockoutPresetTextTitle => lockout::preset_text_title(),
            Self::LockoutPresetText { names } => lockout::preset_text(names),
            Self::LockoutTemplateTitle => lockout::template_title(),
            Self::LockoutTemplate { names } => lockout::template(names),
            Self::LockoutSettleTitle { restore } => lockout::settle_title(*restore),
            Self::LockoutSettle { names } => lockout::settle(names),
            Self::LockoutNextRestart => lockout::next_restart(),
            Self::LockoutApply { names } => lockout::apply(names),
            Self::LockoutGenerate { names } => lockout::generate(names),
            // (lockout: arms above this line)

            // presets
            // (presets: arms above this line)

            // outcomes
            Self::DeviceWithoutName => outcomes::device_without_name(),
            Self::RuleWithoutName => outcomes::rule_without_name(),
            Self::DeviceRuleAddedNotAllowed { device } => {
                outcomes::device_rule_added_not_allowed(device)
            }
            Self::DeviceDenied { device } => outcomes::device_denied(device),
            Self::DeviceNotRunning { device } => outcomes::device_not_running(device),
            Self::DeviceGone { device } => outcomes::device_gone(device),
            Self::DeviceShadowed { device } => outcomes::device_shadowed(device),
            Self::DeviceFailed { device, detail } => outcomes::device_failed(device, detail),
            Self::RuleDenied { rule } => outcomes::rule_denied(rule),
            Self::RuleNotRunning { rule } => outcomes::rule_not_running(rule),
            Self::RuleChanged { rule } => outcomes::rule_changed(rule),
            Self::RuleFailed { rule, detail } => outcomes::rule_failed(rule, detail),
            Self::RulesNotListedDenied => outcomes::rules_not_listed_denied(),
            Self::RulesNotListed { detail } => outcomes::rules_not_listed(detail),
            Self::DevicesNotListedDenied => outcomes::devices_not_listed_denied(),
            Self::ServiceNotRunning => outcomes::service_not_running(),
            Self::DevicesNotListed { detail } => outcomes::devices_not_listed(detail),
            Self::WriteLockedOut { names } => outcomes::write_locked_out(names),
            Self::WriteNothingChosen => outcomes::write_nothing_chosen(),
            Self::WriteDenied => outcomes::write_denied(),
            Self::WriteServiceStopped => outcomes::write_service_stopped(),
            Self::WriteFailed { detail } => outcomes::write_failed(detail),
            Self::SettleDenied => outcomes::settle_denied(),
            Self::SettleFailed { detail } => outcomes::settle_failed(detail),
            Self::JournalUnreadable { detail } => outcomes::journal_unreadable(detail),
            Self::FileProblem {
                file,
                problem,
                path,
            } => outcomes::file_problem(*file, problem, path),
            // (outcomes: arms above this line)
        }
    }
}

/// One message of each variant, with values, for the tests that hold every message to the rules.
#[cfg(test)]
pub fn samples() -> Vec<Message> {
    let mut all: Vec<Message> = [
        Kind::Keyboard,
        Kind::Mouse,
        Kind::Input,
        Kind::Storage,
        Kind::Hub,
        Kind::Bluetooth,
        Kind::Audio,
        Kind::Camera,
        Kind::Printer,
        Kind::Network,
        Kind::SmartCard,
        Kind::Other,
    ]
    .into_iter()
    .map(Message::DeviceKind)
    .chain(PortKind::ALL.into_iter().map(Message::PortKind))
    .chain([
        Message::ListSeparator,
        Message::LabelColon {
            label: "Name".into(),
        },
        Message::DeviceKinds {
            kind: Kind::Keyboard,
            also: vec![Kind::Storage, Kind::Audio],
        },
    ])
    .collect();
    all.extend(names::samples());
    all.extend(lockout::samples());
    all.extend(presets::samples());
    all.extend(outcomes::samples());
    all
}

fn kind_name(kind: Kind) -> Entry {
    match kind {
        Kind::Keyboard => tr("@label kind of USB device", "Keyboard"),
        Kind::Mouse => tr("@label kind of USB device", "Mouse"),
        Kind::Input => tr("@label kind of USB device", "Input device"),
        Kind::Storage => tr("@label kind of USB device", "Storage"),
        Kind::Hub => tr("@label kind of USB device", "Hub"),
        Kind::Bluetooth => tr("@label kind of USB device", "Bluetooth adapter"),
        Kind::Audio => tr("@label kind of USB device", "Audio"),
        Kind::Camera => tr("@label kind of USB device", "Camera"),
        Kind::Printer => tr("@label kind of USB device", "Printer"),
        Kind::Network => tr("@label kind of USB device", "Network or modem"),
        Kind::SmartCard => tr("@label kind of USB device", "Smart card reader"),
        Kind::Other => tr("@label kind of USB device", "Other device"),
    }
}

fn port_kind_name(kind: PortKind) -> Entry {
    match kind {
        PortKind::Input => tr(
            "@item:inlistbox kind of USB device",
            "Keyboards, mice and other input devices",
        ),
        PortKind::Storage => tr("@item:inlistbox kind of USB device", "Storage"),
        PortKind::Audio => tr("@item:inlistbox kind of USB device", "Audio"),
        PortKind::Camera => tr("@item:inlistbox kind of USB device", "Cameras"),
        PortKind::Printer => tr("@item:inlistbox kind of USB device", "Printers"),
        PortKind::Network => tr(
            "@item:inlistbox kind of USB device",
            "Network adapters and modems",
        ),
        PortKind::SmartCard => tr("@item:inlistbox kind of USB device", "Smart card readers"),
        PortKind::Hub => tr("@item:inlistbox kind of USB device", "Hubs and docks"),
        PortKind::Bluetooth => tr("@item:inlistbox kind of USB device", "Bluetooth adapters"),
    }
}
