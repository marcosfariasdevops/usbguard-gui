//! The Presets page and the pages of a preset's rules and text (`PresetsPage.qml`, `PresetRulesPage.qml`, `PresetTextPage.qml`), with
//! their dialogs. See [`super`] for how a group declares its words.
//!
//! A title that holds a preset's name is a sentence (`@info:title`), written as the title reads: the adapter's title
//! capitalization would change the words of the name too.

use crate::text::{Entry, Message, Value, tr, trn};

fixed! {
    // the Presets page
    Title => tr("@title", "Presets"),
    /// The name a preset made from the connected devices is given first.
    DefaultGenerated => tr("@item default name of a preset made from the connected devices", "Connected devices"),
    /// The name a preset made from the rules `USBGuard` has is given first.
    DefaultCurrent => tr("@item default name of a preset made from the rules USBGuard has now", "Current rules"),
    NewPreset => tr("@action:button", "New preset").asks(),
    Import => tr("@action:button", "Import").asks(),
    ImportHint => tr("@info:tooltip", "Make a preset from a USBGuard rule file. Nothing is applied."),
    FromDevices => tr("@action:button", "From connected devices").asks(),
    SaveAll => tr("@action:button", "Save all"),
    SaveAllHint => tr("@info:tooltip", "Save every preset with unsaved changes. Each one asks for your password."),
    ReadingDevices => tr("@info", "Reading the connected devices…"),
    Working => tr("@info", "Working… a password prompt may be waiting."),
    /// Without the helper's store the presets are plain files.
    Unprotected => tr(
        "@info",
        "These presets are files in your home folder: they are not protected against other programs you run. Install the app's helper to keep presets where only a password can change them.",
    ),
    ReadingSaved => tr("@info", "Reading the saved presets…"),
    SaveInto => tr("@action:button", "Save into preset"),
    SaveIntoHint => tr("@info:tooltip", "Make the preset hold the rules USBGuard has now"),
    ReapplyPreset => tr("@action:button", "Re-apply preset").asks(),
    ReapplyHint => tr("@info:tooltip", "Make the rules USBGuard has the preset's again"),
    NoneActive => tr(
        "@info",
        "No preset is active. Save the rules USBGuard has now as a preset to keep them and to see when they change.",
    ),
    SaveAs => tr("@action:button", "Save as preset").asks(),
    /// Under the broad rules of a preset just imported.
    ImportedBroad => tr(
        "@info",
        "The preset is not reviewed. Apply shows these rules again, so you can check them before they take effect.",
    ),
    // the dialog that makes, renames or copies a preset
    GenerateTitle => tr("@title:window", "Preset from connected devices"),
    RenameTitle => tr("@title:window", "Rename preset"),
    DuplicateTitle => tr("@title:window", "Duplicate preset"),
    SaveLiveTitle => tr("@title:window", "Save as preset"),
    NewTitle => tr("@title:window", "New preset"),
    Generate => tr("@action:button", "Generate"),
    Rename => tr("@action:button", "Rename"),
    Duplicate => tr("@action:button", "Duplicate"),
    Save => tr("@action:button", "Save"),
    Create => tr("@action:button", "Create"),
    GenerateExplained => tr(
        "@info",
        "The preset gets one rule for each USB device that is allowed now. Devices that are blocked now get none.",
    ),
    Name => tr("@label:textbox", "Name"),
    NameAccessible => tr("@info:accessible the name of the preset's name field", "Name"),
    RulesExplained => tr(
        "@info",
        "Rules, one per line, in USBGuard's rule language. Comments and lines this app does not understand are kept as written. Leave it empty for a preset with no rules.",
    ),
    RulesPlaceholder => tr("@info:placeholder an example of a rule", "allow id 1234:5678 name \"Example\""),
    RulesAccessible => tr("@info:accessible the name of the field for the preset's rules", "Rules"),
    // the Apply review
    /// Applying writes nothing: the rules are the preset's already.
    NothingToWrite => tr("@info", "The rules USBGuard has are already these. Nothing is written."),
    Apply => tr("@action:button", "Apply"),
    ApplyAnyway => tr("@action:button", "Apply anyway"),
    BroadBeforeApply => tr(
        "@info",
        "Check these rules before you apply, those the policy has already included: each can let in more than the one device you have in mind.",
    ),
    RemovesEverything => tr(
        "@info {dir} is the directory of the rule files an administrator adds",
        "Every rule USBGuard has that the preset lacks is removed, including rules an administrator put in {dir}, and the preset's rules are all written to USBGuard's last rule file.",
    )
    .with("dir", "/etc/usbguard/rules.d"),

    // the Save reviews
    SaveNew => tr(
        "@info",
        "The preset is kept where only a password can change it, with these rules. The password prompt that follows counts them: check that it says the same.",
    ),
    SaveChanged => tr(
        "@info",
        "The saved copy changes as below; nothing is applied. The password prompt that follows counts the changes: check that it says the same.",
    ),
    SaveAllTitle => tr("@title:window", "Save all presets?"),
    // import and export
    ImportTitle => tr("@title:window", "Import preset"),
    RuleFiles => tr("@item:inlistbox file type", "USBGuard rule files (*.conf *.rules)"),
    AllFiles => tr("@item:inlistbox file type", "All files (*)"),
    ConfFiles => tr("@item:inlistbox file type", "USBGuard rule files (*.conf)"),
    // delete and discard
    DeleteTitle => tr("@title:window", "Delete this preset?"),
    Delete => tr("@action:button", "Delete"),
    DiscardTitle => tr("@title:window", "Discard unsaved changes?"),
    Discard => tr("@action:button", "Discard"),
    // the list
    Empty => tr("@info", "There are no presets"),
    EmptyExplained => tr(
        "@info",
        "A preset is a named set of rules, such as “Home dock” or “Travel”. Make one from the devices that are allowed now, or write one.",
    ),
    ActiveModified => tr("@info the active preset no longer matches the rules", "Active, modified"),
    Active => tr("@info the preset USBGuard's rules were last moved to", "Active"),
    Unsaved => tr("@info the preset has changes that are not in its saved copy", "Unsaved changes"),
    NotSaved => tr("@info the preset is a draft the helper's store does not hold", "Not saved yet"),
    NotReviewed => tr("@info the preset was imported and has not been applied yet", "Not reviewed"),
    NotReviewedHint => tr(
        "@info:tooltip",
        "This preset was imported and has not been applied yet. Applying it shows its rules first.",
    ),
    SaveHint => tr(
        "@info:tooltip",
        "Keep these rules where only a password can change them. Shows what changes, then asks for your password.",
    ),
    Reapply => tr("@action:button", "Re-apply").asks(),
    ApplyAsks => tr("@action:button", "Apply").asks(),
    EndPausedFirst => tr("@info:tooltip", "End Paused first"),
    NotUnderstood => tr("@info:tooltip", "Lines of this preset are not understood"),
    StoreNotRead => tr("@info:tooltip", "The saved presets are not read yet"),
    SaveFirst => tr("@info:tooltip", "Save this preset first"),
    AppliesSaved => tr("@info:tooltip", "Applies the saved copy, without the unsaved changes"),
    DiscardChanges => tr("@action:button", "Discard changes").asks(),
    DiscardHint => tr("@info:tooltip", "Go back to the saved copy"),
    EditRules => tr("@action:button", "Edit rules"),
    EditAsText => tr("@action:button", "Edit as text"),
    RenameAsks => tr("@action:button", "Rename").asks(),
    ExportAsks => tr("@action:button", "Export").asks(),
    ExportHint => tr("@info:tooltip", "Save this preset as a USBGuard rule file"),
    DuplicateAsks => tr("@action:button", "Duplicate").asks(),
    DeleteAsks => tr("@action:button", "Delete").asks(),

    // the rules of a preset
    RulesTitle => tr("@title", "Rules"),
    /// What a rule that names no device is called in a sentence.
    ThisRule => tr("@item a rule that names no device", "this rule"),
    DeleteAnyway => tr("@action:button", "Delete anyway"),
    EnableAnyway => tr("@action:button", "Enable anyway"),
    DisableAnyway => tr("@action:button", "Disable anyway"),
    MoveAnyway => tr("@action:button", "Move anyway"),
    ChangeAnyway => tr("@action:button", "Change anyway"),
    AddRule => tr("@action:button", "Add rule").asks(),
    EditAsTextHint => tr("@info:tooltip", "Edit the whole preset in USBGuard's rule language, comments included"),
    ApplyHint => tr("@info:tooltip", "Make the rules USBGuard has this preset's"),
    PresetGone => tr("@info", "That preset no longer exists."),
    CheckingDevices => tr("@info", "Checking the connected devices…"),
    OrderExplained => tr(
        "@info",
        "USBGuard checks these rules from the top: the first rule that matches a device decides it, and a device no rule matches gets the default for unknown devices. Changes are saved in the preset; USBGuard's rules change only when the preset is applied.",
    ),
    DeleteRuleTitle => tr("@title:window", "Delete this rule?"),
    AddRuleTitle => tr("@title:window", "Add rule"),
    Add => tr("@action:button", "Add"),
    AddedLast => tr("@info", "The rule is added last. Move it up if an earlier rule would decide the device first."),
    FromDevice => tr("@option:radio", "Allow a connected device"),
    Device => tr("@label:listbox", "Device"),
    DeviceAccessible => tr("@info:accessible the name of the list of connected devices", "Device"),
    OnlyPort => tr("@option:check", "Only in this port"),
    TypeRule => tr("@option:radio", "Type a rule"),
    RulePlaceholder => tr("@info:placeholder an example of a rule", "block id 1234:5678 name \"Example\""),
    RuleAccessible => tr("@info:accessible the name of the field for a typed rule", "Rule"),
    NoRules => tr("@info", "This preset has no rules"),
    NoRulesExplained => tr(
        "@info",
        "Every device then gets the default for unknown devices. Add a rule for a connected device, or type one.",
    ),
    EveryDevice => tr("@info:heading a rule that matches every device", "Every device"),
    MatchingDevices => tr("@info:heading a rule that names no device", "Devices that match this rule"),
    Disabled => tr("@info the rule is disabled: kept in the preset, not applied", "Disabled, not applied"),
    Conditional => tr("@info the rule has an if clause", "Only under a condition"),
    RuleTextAccessible => tr("@info:accessible the name of the rule's text", "Rule text"),
    EnabledHint => tr(
        "@info:tooltip",
        "Enabled: USBGuard gets this rule when the preset is applied. Disable it to keep it in the preset without applying it.",
    ),
    DisabledHint => tr("@info:tooltip", "Disabled: kept in the preset, not applied. Enable it to apply it."),
    MoveUp => tr("@action:button", "Move up"),
    MoveUpHint => tr("@info:tooltip", "Check this rule one place earlier"),
    MoveDown => tr("@action:button", "Move down"),
    MoveDownHint => tr("@info:tooltip", "Check this rule one place later"),
    ChangeTo => tr("@action:button", "Change to"),
    Allow => tr("@action:inmenu what a rule does", "Allow"),
    Block => tr("@action:inmenu what a rule does", "Block"),
    Reject => tr("@action:inmenu what a rule does", "Reject"),
    HideRuleText => tr("@action:button", "Hide rule text"),
    ShowRuleText => tr("@action:button", "Show rule text"),

    // a preset as rule text
    RuleTextTitle => tr("@title", "Rule text"),
    SavedActive => tr("@info", "Saved. USBGuard's rules change when the preset is applied."),
    SavedInactive => tr("@info", "Saved in the preset. USBGuard's rules do not change."),
    SaveTextHint => tr("@info:tooltip", "Save the text in the preset"),
    DiscardChangesNow => tr("@action:button", "Discard changes"),
    SaveOrDiscardFirst => tr("@info:tooltip", "Save or discard your changes first"),
    SaveAnyway => tr("@action:button", "Save anyway"),
    DiscardYoursTitle => tr("@title:window", "Discard your changes?"),
    DiscardText => tr("@info", "The rule text was changed and not saved. Going back discards the changes."),
    TextExplained => tr(
        "@info",
        "One rule per line in USBGuard's rule language; lines starting with # are comments. USBGuard checks the rules from the top and the first that matches a device decides it. Saving keeps the text in the preset; USBGuard's rules change only when the preset is applied.",
    ),
    GoToError => tr("@action:button", "Go to error"),
}

/// The words of these pages made from values.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Page {
    /// The heading over the rules a change adds.
    RulesAdded { count: u64 },
    /// The heading over the rules a change removes.
    RulesRemoved { count: u64 },
    /// The heading over the rules a change moves.
    RulesMoved { count: u64 },
    /// How many password prompts an apply takes: 0 when it writes nothing.
    Prompts { count: u64 },
    /// What Apply does, and how many password prompts it takes.
    ApplyIntro { prompts: u64 },
    /// The active preset no longer matches the rules `USBGuard` has.
    ActiveModified { preset: String },
    /// The name a copy of a preset is given first.
    CopyName { preset: String },
    /// The title of the Apply review.
    ApplyTitle { preset: String },
    /// The devices Apply leaves blocked because their hub is not allowed, one per line.
    HeldHub { count: u64, names: String },
    /// The devices a condition decides, which Apply leaves as they are, one per line.
    HeldCondition { count: u64, names: String },
    /// The devices a match or device rule decides, which Apply leaves as they are, one per line.
    HeldUnapplicable { count: u64, names: String },
    /// The title of the Save review.
    SaveTitle { preset: String },
    /// What Save all does with `count` presets.
    SaveAllIntro { count: u64 },
    /// A saved preset in the Save all review: the rules it adds, removes and moves.
    SaveAllSaved {
        preset: String,
        added: u64,
        removed: u64,
        moved: u64,
    },
    /// A preset never saved in the Save all review, with its number of rules.
    SaveAllNew { preset: String, count: u64 },
    /// The title of the file dialog that exports a preset.
    ExportTitle { preset: String },
    /// What deleting a preset does.
    DeleteText { preset: String },
    /// What discarding a preset's unsaved changes does.
    DiscardText { preset: String },
    /// What a preset holds, in its row.
    Summary(PresetFacts),
    /// A preset's number of rules, in its summary.
    RuleCount { count: u64 },
    /// A preset's number of broad rules, in its summary.
    BroadCount { count: u64 },
    /// A preset's number of disabled rules, in its summary.
    DisabledCount { count: u64 },
    /// A preset's number of lines not understood, in its summary.
    UnreadableCount { count: u64 },
    /// Facts about one thing, in the order given, in one summary line.
    Facts(Vec<Value>),
    /// The accessible name of a preset file that cannot be used.
    UnusableFile { path: String },
    /// The accessible name of a preset: its name and its summary.
    PresetAccessible { preset: String, summary: String },
    /// The title of the page of a preset's rules.
    RulesOf { preset: String },
    /// The title of the page of a preset's rule text.
    RuleTextOf { preset: String },
    /// The active preset has changed and is not applied.
    ChangedActive { preset: String },
    /// Lines of the preset are not understood.
    Unreadable { count: u64 },
    /// What deleting a rule from the preset does; `device` is what the rule is for.
    DeleteRuleText { device: String },
    /// What a rule does: `target` Allow, Block or Reject, `reach` which devices, both in words.
    Decision { target: String, reach: String },
    /// What a rule says besides its decision.
    Details(RuleFacts),
    /// The port a rule names, in its details.
    Port { port: String },
    /// The accessible name of a rule: its place in the order (from 1), its title, what it does, and whether it is
    /// disabled.
    RuleAccessible {
        position: u64,
        title: String,
        decision: String,
        disabled: bool,
    },
    /// What a disabled rule does, in its accessible name.
    DisabledDecision { decision: String },
    /// A rule's place in the order, from 1.
    Position { position: u64 },
    /// The maker and product a rule names, from the USB ID database, and its USB ID.
    Maker { maker: String, id: String },
    /// The accessible name of a rule's switch; `device` is what the rule is for.
    RuleEnabled { device: String },
}

/// What a preset's row says it holds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
// why: each flag is a fact the row shows or not, and they are independent
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is a fact of its own that the summary shows or leaves out"
)]
pub struct PresetFacts {
    /// It is the active preset.
    pub active: bool,
    /// It is the active preset and the rules `USBGuard` has no longer match it.
    pub modified: bool,
    /// It has changes that are not in its saved copy.
    pub unsaved: bool,
    /// It was ever saved.
    pub saved: bool,
    /// It was imported and not applied yet.
    pub not_reviewed: bool,
    pub rules: u64,
    pub broad: u64,
    pub disabled: u64,
    /// Lines not understood.
    pub unreadable: u64,
}

/// What a rule's row says besides its decision.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RuleFacts {
    pub disabled: bool,
    /// The port it names, or empty.
    pub port: String,
    /// The kinds of device it is for, in words, or empty.
    pub kinds: String,
    /// A condition decides it.
    pub conditional: bool,
    /// Its comment, or empty.
    pub comment: String,
}

const fn fixed(fixed: Fixed) -> Message {
    Message::Fixed(super::Fixed::Presets(fixed))
}

const fn page(page: Page) -> Message {
    Message::Page(super::Page::Presets(page))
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
        .with("rest", page(Page::Facts(rest.to_vec()))),
    }
}

/// A message whose one value is the name of a preset.
fn named(entry: Entry, preset: &str) -> Entry {
    entry.with("preset", preset)
}

impl PresetFacts {
    fn entry(&self) -> Entry {
        let mut parts: Vec<Value> = Vec::new();
        if self.active {
            parts.push(
                fixed(if self.modified {
                    Fixed::ActiveModified
                } else {
                    Fixed::Active
                })
                .into(),
            );
        }
        if self.unsaved {
            parts.push(
                fixed(if self.saved {
                    Fixed::Unsaved
                } else {
                    Fixed::NotSaved
                })
                .into(),
            );
        }
        if self.not_reviewed {
            parts.push(fixed(Fixed::NotReviewed).into());
        }
        parts.push(page(Page::RuleCount { count: self.rules }).into());
        let counted = [
            (self.broad, Page::BroadCount { count: self.broad }),
            (
                self.disabled,
                Page::DisabledCount {
                    count: self.disabled,
                },
            ),
            (
                self.unreadable,
                Page::UnreadableCount {
                    count: self.unreadable,
                },
            ),
        ];
        parts.extend(
            counted
                .into_iter()
                .filter(|(n, _)| *n > 0)
                .map(|(_, p)| page(p).into()),
        );
        facts(&parts)
    }
}

impl RuleFacts {
    fn entry(&self) -> Entry {
        let mut parts: Vec<Value> = Vec::new();
        if self.disabled {
            parts.push(fixed(Fixed::Disabled).into());
        }
        if !self.port.is_empty() {
            parts.push(
                page(Page::Port {
                    port: self.port.clone(),
                })
                .into(),
            );
        }
        if !self.kinds.is_empty() {
            parts.push(self.kinds.as_str().into());
        }
        if self.conditional {
            parts.push(fixed(Fixed::Conditional).into());
        }
        if !self.comment.is_empty() {
            parts.push(self.comment.as_str().into());
        }
        facts(&parts)
    }
}

impl Page {
    /// The words before translation, with their values.
    #[must_use]
    pub fn entry(&self) -> Entry {
        match self {
            Self::RulesAdded { count } => rules_added(*count),
            Self::RulesRemoved { count } => rules_removed(*count),
            Self::RulesMoved { count } => rules_moved(*count),
            Self::Prompts { count } => prompts(*count),
            Self::ApplyIntro { prompts } => apply_intro(*prompts),
            Self::ActiveModified { preset } => active_modified(preset),
            Self::CopyName { preset } => copy_name(preset),
            Self::ApplyTitle { preset } => apply_title(preset),
            Self::HeldHub { count, names } => held_hub(*count, names),
            Self::HeldCondition { count, names } => held_condition(*count, names),
            Self::HeldUnapplicable { count, names } => held_unapplicable(*count, names),
            Self::SaveTitle { preset } => save_title(preset),
            Self::SaveAllIntro { count } => save_all_intro(*count),
            Self::SaveAllSaved {
                preset,
                added,
                removed,
                moved,
            } => save_all_saved(preset, *added, *removed, *moved),
            Self::SaveAllNew { preset, count } => save_all_new(preset, *count),
            Self::ExportTitle { preset } => export_title(preset),
            Self::DeleteText { preset } => delete_text(preset),
            Self::DiscardText { preset } => discard_text(preset),
            Self::Summary(facts) => facts.entry(),
            Self::RuleCount { count } => rule_count(*count),
            Self::BroadCount { count } => broad_count(*count),
            Self::DisabledCount { count } => disabled_count(*count),
            Self::UnreadableCount { count } => unreadable_count(*count),
            Self::Facts(parts) => facts(parts),
            Self::UnusableFile { path } => unusable_file(path),
            Self::PresetAccessible { preset, summary } => preset_accessible(preset, summary),
            Self::RulesOf { preset } => rules_of(preset),
            Self::RuleTextOf { preset } => rule_text_of(preset),
            Self::ChangedActive { preset } => changed_active(preset),
            Self::Unreadable { count } => unreadable(*count),
            Self::DeleteRuleText { device } => delete_rule_text(device),
            Self::Decision { target, reach } => decision(target, reach),
            Self::Details(facts) => facts.entry(),
            Self::Port { port } => {
                tr("@info {port} is a port name", "Port {port}").with("port", port.as_str())
            }
            Self::RuleAccessible {
                position,
                title,
                decision,
                disabled,
            } => rule_accessible(*position, title, decision, *disabled),
            Self::DisabledDecision { decision } => disabled_decision(decision),
            Self::Position { position } => tr(
                "@info the place of a rule in the order, {position} a number",
                "{position}.",
            )
            .with("position", position.to_string()),
            Self::Maker { maker, id } => tr(
                "@info {maker} is the vendor and product from the USB ID database, {id} the USB ID",
                "{maker} ({id})",
            )
            .with("maker", maker.as_str())
            .with("id", id.as_str()),
            Self::RuleEnabled { device } => tr(
                "@info:accessible the name of a rule's switch, {device} is a device name",
                "Rule enabled: {device}",
            )
            .with("device", device.as_str()),
        }
    }
}

// the Apply review

fn rules_added(count: u64) -> Entry {
    trn(
        "@info:heading {count} is a number of rules",
        "{count} rule added",
        "{count} rules added",
        count,
    )
}

fn rules_removed(count: u64) -> Entry {
    trn(
        "@info:heading {count} is a number of rules",
        "{count} rule removed",
        "{count} rules removed",
        count,
    )
}

fn rules_moved(count: u64) -> Entry {
    trn(
        "@info:heading {count} is a number of rules",
        "{count} rule moved",
        "{count} rules moved",
        count,
    )
}

fn prompts(count: u64) -> Entry {
    if count == 0 {
        return Fixed::NothingToWrite.entry();
    }
    trn(
        "@info {count} is the number of password prompts",
        "This asks for your password once.",
        "This asks for your password {count} times, once for each change.",
        count,
    )
}

fn apply_intro(prompts: u64) -> Entry {
    tr(
        "@info {prompts} says how many password prompts it takes",
        "The rules USBGuard has become the preset's, in its order, and the connected devices follow them now. {prompts}",
    )
    .with("prompts", page(Page::Prompts { count: prompts }))
}

fn apply_title(preset: &str) -> Entry {
    named(
        tr(
            "@info:title the title of a dialog, {preset} is the name of a preset",
            "Apply “{preset}”?",
        ),
        preset,
    )
}

fn held_hub(count: u64, names: &str) -> Entry {
    trn(
        "@info {names} is a list of device names, one per line; {count} their number, which the English leaves out",
        "Apply leaves this device blocked: the hub it is plugged into is not allowed:\n{names}",
        "Apply leaves these devices blocked: the hub they are plugged into is not allowed:\n{names}",
        count,
    )
    .with("names", names)
}

fn held_condition(count: u64, names: &str) -> Entry {
    trn(
        "@info {names} is a list of device names, one per line; {count} their number, which the English leaves out",
        "The rules do not settle this device (a condition decides), so Apply leaves it as it is:\n{names}",
        "The rules do not settle these devices (a condition decides), so Apply leaves them as they are:\n{names}",
        count,
    )
    .with("names", names)
}

fn held_unapplicable(count: u64, names: &str) -> Entry {
    trn(
        "@info {names} is a list of device names, one per line; {count} their number, which the English leaves out",
        "A match or device rule decides this device, which USBGuard cannot apply, so Apply leaves it as it is:\n{names}",
        "A match or device rule decides these devices, which USBGuard cannot apply, so Apply leaves them as they are:\n{names}",
        count,
    )
    .with("names", names)
}

// the Save reviews and the other dialogs of the Presets page

fn save_title(preset: &str) -> Entry {
    named(
        tr(
            "@info:title the title of a dialog, {preset} is the name of a preset",
            "Save “{preset}”?",
        ),
        preset,
    )
}

fn save_all_intro(count: u64) -> Entry {
    trn(
        "@info {count} is the number of presets, which the English leaves out",
        "This preset is saved with one password prompt. Check that the prompt counts the same.",
        "These presets are saved one after the other, with one password prompt each. Check that each prompt counts the same.",
        count,
    )
}

fn save_all_saved(preset: &str, added: u64, removed: u64, moved: u64) -> Entry {
    named(
        tr(
            "@item {preset} is the name of a preset, {added} {removed} {moved} numbers of rules",
            "“{preset}”: {added} added, {removed} removed, {moved} moved",
        ),
        preset,
    )
    .with("added", added.to_string())
    .with("removed", removed.to_string())
    .with("moved", moved.to_string())
}

fn save_all_new(preset: &str, count: u64) -> Entry {
    named(
        trn(
            "@item {preset} is the name of a preset that was never saved, {count} its number of rules",
            "“{preset}” (new): {count} rule",
            "“{preset}” (new): {count} rules",
            count,
        ),
        preset,
    )
}

fn copy_name(preset: &str) -> Entry {
    named(
        tr("@item {preset} is the name of a preset", "{preset} copy"),
        preset,
    )
}

fn export_title(preset: &str) -> Entry {
    named(
        tr(
            "@info:title the title of a file dialog, {preset} is the name of a preset",
            "Export “{preset}”",
        ),
        preset,
    )
}

fn delete_text(preset: &str) -> Entry {
    named(
        tr(
            "@info {preset} is the name of a preset",
            "“{preset}” is removed from this computer. The rules USBGuard has now do not change.",
        ),
        preset,
    )
}

fn discard_text(preset: &str) -> Entry {
    named(
        tr(
            "@info {preset} is the name of a preset",
            "The changes to “{preset}” since it was last saved are lost. Its saved copy stays as it is.",
        ),
        preset,
    )
}

fn active_modified(preset: &str) -> Entry {
    named(
        tr(
            "@info {preset} is the name of a preset",
            "The rules USBGuard has no longer match the active preset “{preset}”: something changed them since it was applied.",
        ),
        preset,
    )
}

// the list of presets

fn rule_count(count: u64) -> Entry {
    trn(
        "@info {count} is the number of rules in a preset",
        "{count} rule",
        "{count} rules",
        count,
    )
}

fn broad_count(count: u64) -> Entry {
    trn(
        "@info {count} is a number of broad rules in the preset",
        "{count} broad rule",
        "{count} broad rules",
        count,
    )
}

fn disabled_count(count: u64) -> Entry {
    trn(
        "@info {count} is a number of disabled rules in the preset",
        "{count} rule disabled",
        "{count} rules disabled",
        count,
    )
}

fn unreadable_count(count: u64) -> Entry {
    trn(
        "@info {count} is a number of lines of the preset",
        "{count} line is not understood and kept as written",
        "{count} lines are not understood and kept as written",
        count,
    )
}

fn unusable_file(path: &str) -> Entry {
    tr(
        "@info:accessible the name of a preset file that cannot be used, {path} its path",
        "Unusable preset file {path}",
    )
    .with("path", path)
}

fn preset_accessible(preset: &str, summary: &str) -> Entry {
    named(
        tr(
            "@info:accessible the name of a preset in the list, {preset} its name, {summary} what it holds",
            "Preset {preset}, {summary}",
        ),
        preset,
    )
    .with("summary", summary)
}

// the pages of a preset's rules and text

fn rules_of(preset: &str) -> Entry {
    named(
        tr(
            "@info:title the title of a page, {preset} is the name of a preset",
            "Rules of “{preset}”",
        ),
        preset,
    )
}

fn rule_text_of(preset: &str) -> Entry {
    named(
        tr(
            "@info:title the title of a page, {preset} is the name of a preset",
            "Rule text of “{preset}”",
        ),
        preset,
    )
}

fn changed_active(preset: &str) -> Entry {
    named(
        tr(
            "@info {preset} is the name of a preset",
            "“{preset}” is the active preset and has changed: the rules USBGuard has are not these until you apply it.",
        ),
        preset,
    )
}

fn unreadable(count: u64) -> Entry {
    trn(
        "@info {count} is a number of lines of the preset",
        "{count} line of this preset is not understood. It is kept as written and not listed here, and the preset cannot be applied until it is fixed or removed.",
        "{count} lines of this preset are not understood. They are kept as written and not listed here, and the preset cannot be applied until they are fixed or removed.",
        count,
    )
}

fn delete_rule_text(device: &str) -> Entry {
    tr(
        "@info {device} is a device name",
        "The rule for “{device}” is removed from the preset. The rules USBGuard has now do not change until the preset is applied.",
    )
    .with("device", device)
}

fn decision(target: &str, reach: &str) -> Entry {
    tr(
        "@info {target} is Allow, Block or Reject, {reach} which devices",
        "{target} {reach}",
    )
    .with("target", target)
    .with("reach", reach)
}

fn rule_accessible(position: u64, title: &str, decision: &str, disabled: bool) -> Entry {
    let decision: Value = if disabled {
        page(Page::DisabledDecision {
            decision: decision.to_owned(),
        })
        .into()
    } else {
        decision.into()
    };
    tr(
        "@info:accessible the name of a rule, {position} its place in the order, {title} its device, {decision} what it does",
        "Rule {position}, {title}, {decision}",
    )
    .with("position", position.to_string())
    .with("title", title)
    .with("decision", decision)
}

fn disabled_decision(decision: &str) -> Entry {
    tr(
        "@info {decision} is what the rule does, the rule is disabled",
        "{decision}, disabled",
    )
    .with("decision", decision)
}

/// One message of each variant of [`Page`], and each form of those that pick their words.
#[cfg(all(test, feature = "catalog"))]
pub(super) fn samples() -> Vec<Message> {
    let named: [fn(String) -> Page; 13] = [
        |preset| Page::ActiveModified { preset },
        |preset| Page::CopyName { preset },
        |preset| Page::ApplyTitle { preset },
        |preset| Page::SaveTitle { preset },
        |preset| Page::ExportTitle { preset },
        |preset| Page::DeleteText { preset },
        |preset| Page::DiscardText { preset },
        |preset| Page::RulesOf { preset },
        |preset| Page::RuleTextOf { preset },
        |preset| Page::ChangedActive { preset },
        |device| Page::DeleteRuleText { device },
        |port| Page::Port { port },
        |decision| Page::DisabledDecision { decision },
    ];
    let counted: [fn(u64) -> Page; 11] = [
        |count| Page::RulesAdded { count },
        |count| Page::RulesRemoved { count },
        |count| Page::RulesMoved { count },
        |count| Page::Prompts { count },
        |prompts| Page::ApplyIntro { prompts },
        |count| Page::SaveAllIntro { count },
        |count| Page::RuleCount { count },
        |count| Page::BroadCount { count },
        |count| Page::DisabledCount { count },
        |count| Page::UnreadableCount { count },
        |count| Page::Unreadable { count },
    ];
    let held: [fn(u64, String) -> Page; 3] = [
        |count, names| Page::HeldHub { count, names },
        |count, names| Page::HeldCondition { count, names },
        |count, names| Page::HeldUnapplicable { count, names },
    ];
    let facts = |all: bool| PresetFacts {
        active: all,
        modified: all,
        unsaved: true,
        saved: all,
        not_reviewed: !all,
        rules: 3,
        broad: u64::from(all),
        disabled: 1,
        unreadable: u64::from(!all),
    };
    let rule = |all: bool| RuleFacts {
        disabled: all,
        port: if all { "1-2".into() } else { String::new() },
        kinds: "Keyboard".into(),
        conditional: all,
        comment: if all { "desk".into() } else { String::new() },
    };
    let mut all: Vec<Page> = named.iter().map(|make| make("Home dock".into())).collect();
    all.extend(counted.iter().flat_map(|make| [make(0), make(1), make(3)]));
    all.extend(held.iter().map(|make| make(2, "Keyboard\nMouse".into())));
    all.extend([
        Page::SaveAllSaved {
            preset: "Home dock".into(),
            added: 1,
            removed: 0,
            moved: 2,
        },
        Page::SaveAllNew {
            preset: "Home dock".into(),
            count: 4,
        },
        Page::Summary(facts(true)),
        Page::Summary(facts(false)),
        Page::Facts(Vec::new()),
        Page::UnusableFile {
            path: "/home/me/.local/share/usbguard-gui/presets/x.json".into(),
        },
        Page::PresetAccessible {
            preset: "Home dock".into(),
            summary: "3 rules".into(),
        },
        Page::Decision {
            target: "Allow".into(),
            reach: "this device".into(),
        },
        Page::Details(rule(true)),
        Page::Details(rule(false)),
        Page::Position { position: 3 },
        Page::Maker {
            maker: "Acme Stick".into(),
            id: "1234:5678".into(),
        },
        Page::RuleEnabled {
            device: "Stick".into(),
        },
    ]);
    all.extend([false, true].map(|disabled| Page::RuleAccessible {
        position: 2,
        title: "Stick".into(),
        decision: "Allow this device".into(),
        disabled,
    }));
    all.into_iter().map(page).collect()
}

#[cfg(test)]
mod tests {
    use super::{super::Page as Group, Page, PresetFacts, RuleFacts};
    use crate::text::{Message, Text};

    fn english(page: Page) -> String {
        Text::english()
            .show(&Message::Page(Group::Presets(page)))
            .text
    }

    #[test]
    fn a_preset_s_summary_reads_as_before() {
        let summary = |active, modified, unsaved, saved| {
            Page::Summary(PresetFacts {
                active,
                modified,
                unsaved,
                saved,
                rules: 1,
                ..PresetFacts::default()
            })
        };
        assert_eq!(english(summary(false, false, false, true)), "1 rule");
        assert_eq!(
            english(summary(true, true, true, true)),
            "Active, modified · Unsaved changes · 1 rule"
        );
        assert_eq!(
            english(Page::Summary(PresetFacts {
                active: true,
                modified: false,
                unsaved: true,
                saved: false,
                not_reviewed: true,
                rules: 4,
                broad: 2,
                disabled: 1,
                unreadable: 3,
            })),
            "Active · Not saved yet · Not reviewed · 4 rules · 2 broad rules · 1 rule disabled · 3 lines are not understood and kept as written"
        );
    }

    #[test]
    fn a_rule_s_details_and_name_read_as_before() {
        let details = |port: &str, comment: &str| {
            Page::Details(RuleFacts {
                port: port.into(),
                comment: comment.into(),
                ..RuleFacts::default()
            })
        };
        assert_eq!(english(details("", "")), "");
        assert_eq!(english(details("", "desk")), "desk");
        assert_eq!(
            english(Page::Details(RuleFacts {
                disabled: true,
                port: "1-2".into(),
                kinds: "Keyboard".into(),
                conditional: true,
                comment: "desk".into(),
            })),
            "Disabled, not applied · Port 1-2 · Keyboard · Only under a condition · desk"
        );
        let accessible = |disabled| Page::RuleAccessible {
            position: 2,
            title: "Stick".into(),
            decision: "Allow this device".into(),
            disabled,
        };
        assert_eq!(
            english(accessible(false)),
            "Rule 2, Stick, Allow this device"
        );
        assert_eq!(
            english(accessible(true)),
            "Rule 2, Stick, Allow this device, disabled"
        );
    }

    #[test]
    fn apply_counts_the_password_prompts() {
        let intro = "The rules USBGuard has become the preset's, in its order, and the connected devices follow them now.";
        assert_eq!(
            english(Page::ApplyIntro { prompts: 0 }),
            format!("{intro} The rules USBGuard has are already these. Nothing is written.")
        );
        assert_eq!(
            english(Page::ApplyIntro { prompts: 1 }),
            format!("{intro} This asks for your password once.")
        );
        assert_eq!(
            english(Page::ApplyIntro { prompts: 3 }),
            format!("{intro} This asks for your password 3 times, once for each change.")
        );
    }

    #[test]
    fn a_title_keeps_the_preset_s_name_as_it_is() {
        assert_eq!(
            english(Page::RulesOf {
                preset: "home dock".into()
            }),
            "Rules of “home dock”"
        );
    }
}
