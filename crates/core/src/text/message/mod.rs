//! Every message of the shared code: its context, its English and the values it is filled with. The words are the
//! glossary's (`docs/glossary.md`); `scripts/i18n/extract.sh` reads them from the calls of [`tr`] and [`trn`] here.

mod desktop;
mod lockout;
mod names;
mod outcomes;
pub mod pages;
pub mod ports;
mod presets;
mod rows;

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
pub use desktop::DeviceButton;
pub use lockout::Question;
use outcomes::AppFile;
pub use outcomes::Fault;
pub use rows::{RowText, RulePage};

/// What a frontend shows, by a typed id: a variant per message, its values as fields.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Message {
    /// What goes between two items of a list in running text.
    ListSeparator,
    /// A form label with the colon after it, which an adapter adds where its guidelines put one.
    LabelColon { label: String },
    /// An action that asks for more before it acts, with the ellipsis after it, which an adapter adds where its
    /// guidelines put one.
    Ellipsis { label: String },
    /// Facts about one thing, in the order given, in one summary line; empty when there is none.
    Facts(Vec<Value>),
    /// The words of a page without values, by page group ([`pages`]).
    Fixed(pages::Fixed),
    /// The words of a page made from values, by page group ([`pages`]).
    Page(pages::Page),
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
    /// Why the protection state is `failed` when Paused could not be ended and the Helper tries again.
    ProtectionEndFailedHint,
    /// What Paused does, before it is turned on.
    PauseExplained,
    /// The current pause lasts until the desktop session ends.
    PauseLogoutStatus,
    /// How long Paused lasts, as the question before it offers it (`protection::pause_choices`).
    PauseLength { minutes: u64 },
    /// What quitting means: with the `minutes` Paused has left (0 when it is not on), and whether
    /// this app runs in the background (`background`), so that no notifications come once it quits.
    QuitExplained { minutes: u64, background: bool },
    /// That Paused has ended; `late` when it ended while the app was not running.
    PausedEnded { late: bool },
    // (names: variants above this line)

    // The lock-out warnings: what blocking or removing something would leave without a keyboard or mouse.
    /// The title of the question before blocking a device that may be the last keyboard or mouse.
    LockoutBlockTitle(crate::guard::Certainty),
    /// Why blocking a device is risky: `device` is how a sentence names it.
    LockoutBlockWhy {
        certainty: crate::guard::Certainty,
        device: Box<RowText>,
    },
    /// The question before blocking: why, and the devices that would stop working.
    LockoutBlock {
        certainty: crate::guard::Certainty,
        device: Box<RowText>,
        names: Vec<String>,
    },
    /// The title of the question before deleting the rule of a device that may be the last keyboard or mouse.
    LockoutDeleteTitle(crate::guard::Certainty),
    /// Why deleting a device's rule is risky: `device` is how a sentence names the rule.
    LockoutDeleteWhy {
        certainty: crate::guard::Certainty,
        device: Box<RowText>,
    },
    /// The question before deleting a rule: why, and the devices that would stop working.
    LockoutDelete {
        certainty: crate::guard::Certainty,
        device: Box<RowText>,
        names: Vec<String>,
    },
    /// The title of the question before a change to a preset's rule that leaves no keyboard or mouse.
    LockoutChangeTitle(lockout::RuleChange),
    /// The question before a change to the rule for a device in a preset: `device` is how a sentence names the rule.
    LockoutChange {
        device: Box<RowText>,
        names: Vec<String>,
    },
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
    /// No preset has the id any more.
    PresetGone,
    /// The password prompt was refused or cancelled, so nothing was changed.
    PasswordRefused,
    /// A change failed for a reason that has no sentence of its own; `detail` is the system's message.
    ChangeNotMade { detail: String },
    /// A change could not be written; `detail` is the system's message.
    ChangeNotSaved { detail: String },
    /// A preset would hold more than the cap of rule text.
    PresetTooLarge,
    /// A preset would hold more rules than the cap.
    PresetTooManyRules,
    /// Apply refused while Paused is on.
    ApplyPaused,
    /// Apply refused: the preset has lines the parser does not understand.
    ApplyUnparsed { count: usize },
    /// Apply refused: the preset is a draft that was never saved.
    ApplyNotSaved,
    /// Apply failed: the `USBGuard` service is not running.
    ApplyNotRunning,
    /// Apply refused: an earlier change is unfinished.
    ApplyPending,
    /// `USBGuard` refused a rule of the preset and nothing was changed.
    ApplyRejected { rule: String, detail: String },
    /// Apply failed for a reason that has no sentence of its own.
    ApplyFailed { detail: String },
    /// A preset was applied.
    Applied { preset: String },
    /// `USBGuard` refused a rule after some changes went through.
    ApplyRejectedHalfWay { rule: String, detail: String },
    /// An apply stopped after some changes went through.
    ApplyHalfWay,
    /// The active preset now holds the rules `USBGuard` has.
    PresetSavedInto { preset: String },
    /// A new preset holds the rules `USBGuard` has and is the active one.
    PresetSavedAsActive { preset: String },
    /// The helper that keeps the saved presets is not running.
    StoreNoHelper,
    /// The folder of the saved presets is not safe.
    StoreUnsafe,
    /// The saved copy of a preset cannot be read.
    StoreDamaged,
    /// The saved presets changed while the password prompt was open.
    StoreChanged,
    /// The store holds as many presets as it can.
    StoreFull { limit: usize },
    /// A line of a preset is not a rule the store takes.
    StoreInvalidRules { detail: String },
    /// A preset's file name cannot be used for a saved preset.
    StoreInvalidId,
    /// The saved presets could not be read.
    StoreUnreadable { detail: String },
    /// An imported file has a line that is not a rule.
    ImportInvalidRule { detail: String },
    /// An imported file is over the cap.
    ImportTooLarge,
    /// An imported file has more rules than the cap.
    ImportTooManyRules,
    /// An imported file is not text.
    ImportNotText,
    /// An imported path is not a regular file.
    ImportNotRegular,
    /// An imported file cannot be read.
    ImportUnreadable { detail: String },
    /// The preset made from an imported file cannot be saved.
    ImportNotSaved { detail: String },
    /// A preset was imported; nothing is applied.
    Imported { preset: String },
    /// A preset was exported as a rule file.
    Exported { preset: String },
    /// A preset was made from the connected devices.
    Generated { preset: String },
    /// A preset was saved where only a password can change it.
    PresetSaved { preset: String },
    /// Save All saved some presets.
    PresetsSaved { count: usize },
    /// A preset with lines the parser does not understand is not exported.
    ExportUnparsed { count: usize },
    /// The connected devices cannot be read: the system refused.
    DevicesDenied,
    /// The connected devices cannot be read: the service is not running.
    DevicesNotRunning,
    /// A preset name is empty, invalid or taken.
    NameUnusable,
    /// A saved preset was saved by a newer version of the app.
    DamagedSavedNewer,
    /// A saved preset cannot be read.
    DamagedSavedUnreadable { detail: String },
    /// A preset file was saved by a newer version of the app.
    DamagedNewer,
    /// A preset file cannot be read.
    DamagedUnreadable { detail: String },
    /// The presets directory cannot be written.
    PresetsUnwritable { detail: String },
    /// The presets directory cannot be listed.
    PresetsUnlistable { path: String, detail: String },
    /// Another preset has the name.
    PresetNameTaken,
    /// A name the prompt would not show as it is.
    PresetNameInvalid,
    /// No rule was typed.
    RuleEmpty,
    /// More than one line was typed as a rule.
    RuleNotOne,
    /// The typed text is not a rule.
    RuleInvalid,
    /// A rule in a preset has to decide.
    RuleNotDeciding,
    /// The preset changed under an open list.
    PresetChanged,
    /// The rule is first or last already.
    RuleAtEdge,
    /// The device to make a rule for is not connected any more.
    AddedDeviceGone,
    /// The rule text has a line that is not a rule.
    TextInvalidRule,
    /// The rule text holds a NUL character.
    TextNul,
    /// The preset changed while its text was open.
    TextChanged,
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
    /// Why something failed, as a clause for the detail of another message; the system's own text is only logged.
    Reason(Fault),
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
    WriteLockedOut { names: Vec<String> },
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

    // The tray menu and the notifications: what the status icon says and offers, and what the user is told outside the window.
    /// The tray icon's title: the app and `state`, the name of its protection state.
    TrayTitle { state: Box<Message> },
    /// Why protection could not be turned back on: the Helper is missing or not allowed, as a clause.
    HelperMissing,
    /// What the tray icon says after a failed attempt to turn protection back on; `why` in words.
    ProtectionNotRestored { why: String },
    /// The tray menu's item that opens the window.
    MenuOpen,
    /// A protection state to change to, in the tray menu.
    MenuProtection(crate::protection::Wanted),
    /// How long Paused lasts, in the tray menu: one of the lengths it is offered for (5, 15 or 60 minutes).
    MenuPauseFor { minutes: u64 },
    /// The tray menu's submenu of the connected devices.
    MenuDevices,
    /// A device in the tray menu, with its state.
    MenuDevice { device: String, state: DeviceTarget },
    /// The tray menu's Quit.
    MenuQuit,
    /// An action of the app's desktop file, as a launcher shows it on the app's icon.
    DesktopAction(crate::desktop::action::Action),
    /// The title of the notification that an action of the desktop file changed nothing.
    NoteActionFailedTitle,
    /// Why the desktop file's Pause changed nothing: Paused cannot be offered on this system.
    PauseUnavailable,
    /// Why an action of the desktop file changed nothing: the daemon is reached, and the
    /// protection state was not known by the time the action gave up waiting for it.
    ActionStateUnknown,
    /// Why the desktop file's Pause changed nothing: the state is Paused already.
    ActionPausedAlready,
    /// Why the desktop file's Pause changed nothing: Paused is not offered from Custom.
    ActionPauseFromCustom,
    /// How long Paused has left, as short as the state's name takes it: minutes rounded up; 0 when it is ending now.
    PausedTime { minutes: u64 },
    /// How long Paused has left, in minutes rounded up; 0 when it is ending now.
    PausedLeft { minutes: u64 },
    /// A device as a notification names it: its name, its maker (empty when not known), its kind and its port.
    NoteDevice {
        device: String,
        vendor: String,
        kind: Kind,
        port: String,
    },
    /// Two paragraphs of a notification.
    NoteParagraphs {
        first: Box<Message>,
        second: Box<Message>,
    },
    /// A button of a device's notification.
    NoteButton(DeviceButton),
    /// The title of a device plugged in and blocked; `second_keyboard` when it says it is a keyboard and one is connected.
    NoteBlockedTitle { second_keyboard: bool },
    /// Why a second keyboard was blocked, after the device (`NoteDevice`).
    NoteSecondKeyboard { device: Box<Message> },
    /// The title of an input device let in while Paused.
    NoteLetInTitle,
    /// Why an input device let in while Paused is told at once, after the device.
    NoteLetIn { device: Box<Message> },
    /// The title of the notification that Paused has ended.
    NotePausedEndedTitle,
    /// How many devices Paused let in, and whether they are blocked in a minute (`blocked_soon`) or stay allowed.
    NoteLetInCount { count: usize, blocked_soon: bool },
    /// The title of a device Paused let in, when it ends.
    NoteLetInDeviceTitle,
    /// The title of a device Paused let in that is kept: it is the last keyboard or mouse.
    NoteKeptTitle,
    /// Why a device Paused let in is kept, after the device.
    NoteKept { device: Box<Message> },
    /// The title of a device Paused let in that could not be blocked.
    NoteNotBlockedTitle,
    /// Why a device Paused let in stays allowed, after the device; `detail` is the system's message.
    NoteNotBlocked {
        device: Box<Message>,
        detail: String,
    },
    /// The title of the list of the devices Paused let in that are blocked now.
    NoteLetInBlockedTitle { count: usize },
    /// The title of the list of the devices blocked while the screen was locked.
    NoteUnlockedTitle { count: usize },
    /// The title of a device action from a notification that changed nothing.
    NoteNotChangedTitle,
    /// A device action from a notification while another change waits for its password.
    NoteBusy,
    // (desktop: variants above this line)
}

impl Message {
    /// The message's words before translation, with its values.
    // why: one arm per message, the one table that lists them all; the words themselves are in each area's file
    #[expect(
        clippy::too_many_lines,
        reason = "one arm per message, the one table that lists them all"
    )]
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
            Self::Ellipsis { label } => tr(
                "@action {label} is the label of an action that asks for more before it acts, followed by its ellipsis",
                "{label}…",
            )
            .with("label", label.as_str()),
            Self::Facts(parts) => facts(parts),
            Self::Fixed(fixed) => fixed.entry(),
            Self::Page(page) => page.entry(),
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
            Self::ProtectionEndFailedHint => names::protection_end_failed_hint(),
            Self::PauseExplained => names::pause_explained(),
            Self::PauseLogoutStatus => names::pause_logout_status(),
            Self::PauseLength { minutes } => names::pause_length(*minutes),
            Self::QuitExplained {
                minutes,
                background,
            } => names::quit_explained(*minutes, *background),
            Self::PausedEnded { late } => names::paused_ended(*late),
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
            Self::PresetGone => presets::preset_gone(),
            Self::PasswordRefused => presets::password_refused(),
            Self::ChangeNotMade { detail } => presets::change_not_made(detail.as_str()),
            Self::ChangeNotSaved { detail } => presets::change_not_saved(detail.as_str()),
            Self::PresetTooLarge => presets::preset_too_large(),
            Self::PresetTooManyRules => presets::preset_too_many_rules(),
            Self::ApplyPaused => presets::apply_paused(),
            Self::ApplyUnparsed { count } => presets::apply_unparsed(*count),
            Self::ApplyNotSaved => presets::apply_not_saved(),
            Self::ApplyNotRunning => presets::apply_not_running(),
            Self::ApplyPending => presets::apply_pending(),
            Self::ApplyRejected { rule, detail } => {
                presets::apply_rejected(rule.as_str(), detail.as_str())
            }
            Self::ApplyFailed { detail } => presets::apply_failed(detail.as_str()),
            Self::Applied { preset } => presets::applied(preset.as_str()),
            Self::ApplyRejectedHalfWay { rule, detail } => {
                presets::apply_rejected_half_way(rule.as_str(), detail.as_str())
            }
            Self::ApplyHalfWay => presets::apply_half_way(),
            Self::PresetSavedInto { preset } => presets::preset_saved_into(preset.as_str()),
            Self::PresetSavedAsActive { preset } => {
                presets::preset_saved_as_active(preset.as_str())
            }
            Self::StoreNoHelper => presets::store_no_helper(),
            Self::StoreUnsafe => presets::store_unsafe(),
            Self::StoreDamaged => presets::store_damaged(),
            Self::StoreChanged => presets::store_changed(),
            Self::StoreFull { limit } => presets::store_full(*limit),
            Self::StoreInvalidRules { detail } => presets::store_invalid_rules(detail.as_str()),
            Self::StoreInvalidId => presets::store_invalid_id(),
            Self::StoreUnreadable { detail } => presets::store_unreadable(detail.as_str()),
            Self::ImportInvalidRule { detail } => presets::import_invalid_rule(detail.as_str()),
            Self::ImportTooLarge => presets::import_too_large(),
            Self::ImportTooManyRules => presets::import_too_many_rules(),
            Self::ImportNotText => presets::import_not_text(),
            Self::ImportNotRegular => presets::import_not_regular(),
            Self::ImportUnreadable { detail } => presets::import_unreadable(detail.as_str()),
            Self::ImportNotSaved { detail } => presets::import_not_saved(detail.as_str()),
            Self::Imported { preset } => presets::imported(preset.as_str()),
            Self::Exported { preset } => presets::exported(preset.as_str()),
            Self::Generated { preset } => presets::generated(preset.as_str()),
            Self::PresetSaved { preset } => presets::preset_saved(preset.as_str()),
            Self::PresetsSaved { count } => presets::presets_saved(*count),
            Self::ExportUnparsed { count } => presets::export_unparsed(*count),
            Self::DevicesDenied => presets::devices_denied(),
            Self::DevicesNotRunning => presets::devices_not_running(),
            Self::NameUnusable => presets::name_unusable(),
            Self::DamagedSavedNewer => presets::damaged_saved_newer(),
            Self::DamagedSavedUnreadable { detail } => {
                presets::damaged_saved_unreadable(detail.as_str())
            }
            Self::DamagedNewer => presets::damaged_newer(),
            Self::DamagedUnreadable { detail } => presets::damaged_unreadable(detail.as_str()),
            Self::PresetsUnwritable { detail } => presets::presets_unwritable(detail.as_str()),
            Self::PresetsUnlistable { path, detail } => {
                presets::presets_unlistable(path.as_str(), detail.as_str())
            }
            Self::PresetNameTaken => presets::preset_name_taken(),
            Self::PresetNameInvalid => presets::preset_name_invalid(),
            Self::RuleEmpty => presets::rule_empty(),
            Self::RuleNotOne => presets::rule_not_one(),
            Self::RuleInvalid => presets::rule_invalid(),
            Self::RuleNotDeciding => presets::rule_not_deciding(),
            Self::PresetChanged => presets::preset_changed(),
            Self::RuleAtEdge => presets::rule_at_edge(),
            Self::AddedDeviceGone => presets::device_gone(),
            Self::TextInvalidRule => presets::text_invalid_rule(),
            Self::TextNul => presets::text_nul(),
            Self::TextChanged => presets::text_changed(),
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
            Self::Reason(fault) => outcomes::fault(fault),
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

            // desktop
            Self::TrayTitle { state } => desktop::tray_title(state),
            Self::HelperMissing => desktop::helper_missing(),
            Self::ProtectionNotRestored { why } => desktop::protection_not_restored(why),
            Self::MenuOpen => desktop::menu_open(),
            Self::MenuProtection(wanted) => desktop::menu_protection(*wanted),
            Self::MenuPauseFor { minutes } => desktop::menu_pause_for(*minutes),
            Self::MenuDevices => desktop::menu_devices(),
            Self::MenuDevice { device, state } => desktop::menu_device(device, *state),
            Self::MenuQuit => desktop::menu_quit(),
            Self::DesktopAction(action) => desktop::desktop_action(*action),
            Self::NoteActionFailedTitle => desktop::note_action_failed_title(),
            Self::PauseUnavailable => desktop::pause_unavailable(),
            Self::ActionStateUnknown => desktop::action_state_unknown(),
            Self::ActionPausedAlready => desktop::action_paused_already(),
            Self::ActionPauseFromCustom => desktop::action_pause_from_custom(),
            Self::PausedTime { minutes } => desktop::paused_time(*minutes),
            Self::PausedLeft { minutes } => desktop::paused_left(*minutes),
            Self::NoteDevice {
                device,
                vendor,
                kind,
                port,
            } => desktop::note_device(device, vendor, *kind, port),
            Self::NoteParagraphs { first, second } => desktop::note_paragraphs(first, second),
            Self::NoteButton(button) => desktop::note_button(*button),
            Self::NoteBlockedTitle { second_keyboard } => {
                desktop::note_blocked_title(*second_keyboard)
            }
            Self::NoteSecondKeyboard { device } => desktop::note_second_keyboard(device),
            Self::NoteLetInTitle => desktop::note_let_in_title(),
            Self::NoteLetIn { device } => desktop::note_let_in(device),
            Self::NotePausedEndedTitle => desktop::note_paused_ended_title(),
            Self::NoteLetInCount {
                count,
                blocked_soon,
            } => desktop::note_let_in_count(*count, *blocked_soon),
            Self::NoteLetInDeviceTitle => desktop::note_let_in_device_title(),
            Self::NoteKeptTitle => desktop::note_kept_title(),
            Self::NoteKept { device } => desktop::note_kept(device),
            Self::NoteNotBlockedTitle => desktop::note_not_blocked_title(),
            Self::NoteNotBlocked { device, detail } => desktop::note_not_blocked(device, detail),
            Self::NoteLetInBlockedTitle { count } => desktop::note_let_in_blocked_title(*count),
            Self::NoteUnlockedTitle { count } => desktop::note_unlocked_title(*count),
            Self::NoteNotChangedTitle => desktop::note_not_changed_title(),
            Self::NoteBusy => desktop::note_busy(),
            // (desktop: arms above this line)
        }
    }
}

/// One message of each variant, with values, for the tests that hold every message to the rules.
#[cfg(all(test, feature = "catalog"))]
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
        Message::Ellipsis {
            label: "Pause".into(),
        },
        Message::DeviceKinds {
            kind: Kind::Keyboard,
            also: vec![Kind::Storage, Kind::Audio],
        },
        Message::Facts(Vec::new()),
        Message::Facts(vec!["Port 1-2".into(), "USB 3".into()]),
    ])
    .collect();
    all.extend(names::samples());
    all.extend(lockout::samples());
    all.extend(presets::samples());
    all.extend(outcomes::samples());
    all.extend(desktop::samples());
    all.extend(pages::samples());
    all
}

/// Facts in one line, one after the other: the first, then the rest joined the same way.
fn facts(parts: &[Value]) -> Entry {
    match parts {
        [] => tr("@info {fact} is a fact about one thing, or nothing", "{fact}").with("fact", ""),
        [only] => tr("@info {fact} is a fact about one thing, or nothing", "{fact}").with("fact", only.clone()),
        [first, rest @ ..] => tr(
            "@info {first} is a fact about one thing and {rest} the facts that follow it, in one summary line",
            "{first} · {rest}",
        )
        .with("first", first.clone())
        .with("rest", Message::Facts(rest.to_vec())),
    }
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
