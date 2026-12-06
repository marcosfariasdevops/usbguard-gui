//! The lock-out warnings: what blocking or removing something would leave without a keyboard or mouse.

use super::super::{Entry, Value, tr};
use crate::editor::Action;
use crate::guard::Certainty;

#[cfg(all(test, feature = "catalog"))]
use super::Message;

/// What a change of a preset's rule is, for the title of its lock-out question.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuleChange {
    Delete,
    Enable,
    Disable,
    Target,
    /// Any other change: a rule moved up or down, or a rule added.
    Move,
}

impl RuleChange {
    /// The change an edit of the rule editor is, by its action and, for [`Action::Enabled`], whether the rule is
    /// turned on.
    #[must_use]
    pub const fn of_action(action: Action, enabling: bool) -> Self {
        match (action, enabling) {
            (Action::Delete, _) => Self::Delete,
            (Action::Enabled, true) => Self::Enable,
            (Action::Enabled, false) => Self::Disable,
            (Action::Target, _) => Self::Target,
            _ => Self::Move,
        }
    }
}

impl super::Message {
    /// The title for a change to a preset's rule: by the rule editor's action and, for [`Action::Enabled`], whether it
    /// turns the rule on.
    #[must_use]
    pub const fn lockout_change_title(action: Action, enabling: bool) -> Self {
        Self::LockoutChangeTitle(RuleChange::of_action(action, enabling))
    }

    /// The devices of a list of names, one per line, as the bridges hand it on.
    #[must_use]
    pub fn lockout_names(lines: &str) -> Vec<String> {
        lines.lines().map(str::to_owned).collect()
    }

    /// How sure a lock-out is: certain, or only possible.
    #[must_use]
    pub const fn lockout_certainty(certain: bool) -> Certainty {
        if certain {
            Certainty::Certain
        } else {
            Certainty::Possible
        }
    }
}

/// The devices that would stop working as one value, one per line.
fn names_value(names: &[String]) -> Value {
    Value::Plain(names.join("\n"))
}

pub fn block_title(certainty: Certainty) -> Entry {
    match certainty {
        Certainty::Certain => tr(
            "@title:window asks before blocking the only keyboard or mouse",
            "Block the only keyboard or mouse?",
        ),
        Certainty::Possible => tr(
            "@title:window asks before blocking a keyboard or mouse that may be the only one",
            "Block a keyboard or mouse?",
        ),
    }
}

pub fn block_why(certainty: Certainty, device: &str) -> Entry {
    match certainty {
        Certainty::Certain => tr(
            "@info {device} is a device name",
            "Blocking “{device}” leaves no keyboard or mouse that is known to keep working. You may not be able to allow anything again from this computer.",
        ),
        Certainty::Possible => tr(
            "@info {device} is a device name",
            "Blocking “{device}” may leave no keyboard or mouse working, depending on conditions in the rules. You may not be able to allow anything again from this computer.",
        ),
    }
    .with("device", device)
}

pub fn block(why: super::Message, names: &[String]) -> Entry {
    tr(
        "@info {why} is why blocking is risky, {names} a list of device names, one per line",
        "{why}\n\nThese would stop working:\n{names}",
    )
    .with("why", why)
    .with("names", names_value(names))
}

pub fn delete_title(certainty: Certainty) -> Entry {
    match certainty {
        Certainty::Certain => tr(
            "@title:window asks before deleting the rule of the only keyboard or mouse",
            "Delete the rule for your only keyboard or mouse?",
        ),
        Certainty::Possible => tr(
            "@title:window asks before deleting the rule of a keyboard or mouse that may be the only one",
            "Delete the rule for a keyboard or mouse?",
        ),
    }
}

pub fn delete_why(certainty: Certainty, device: &str) -> Entry {
    match certainty {
        Certainty::Certain => tr(
            "@info {device} is a device name",
            "Deleting the rule for “{device}” leaves no keyboard or mouse that is known to keep working after it is plugged in again. You may not be able to allow anything again from this computer.",
        ),
        Certainty::Possible => tr(
            "@info {device} is a device name",
            "Deleting the rule for “{device}” may leave no keyboard or mouse working after it is plugged in again, depending on conditions in the rules. You may not be able to allow anything again from this computer.",
        ),
    }
    .with("device", device)
}

pub fn delete(why: super::Message, names: &[String]) -> Entry {
    tr(
        "@info {why} is why deleting is risky, {names} a list of device names, one per line",
        "{why}\n\nThese would stop working:\n{names}",
    )
    .with("why", why)
    .with("names", names_value(names))
}

pub fn change_title(change: RuleChange) -> Entry {
    match change {
        RuleChange::Delete => tr(
            "@title:window asks before a change to a preset's rule that would leave no keyboard or mouse",
            "Delete the rule for a keyboard or mouse?",
        ),
        RuleChange::Enable => tr(
            "@title:window asks before a change to a preset's rule that would leave no keyboard or mouse",
            "Enable the rule for a keyboard or mouse?",
        ),
        RuleChange::Disable => tr(
            "@title:window asks before a change to a preset's rule that would leave no keyboard or mouse",
            "Disable the rule for a keyboard or mouse?",
        ),
        RuleChange::Target => tr(
            "@title:window asks before a change to a preset's rule that would leave no keyboard or mouse",
            "Stop a keyboard or mouse?",
        ),
        RuleChange::Move => tr(
            "@title:window asks before a change to a preset's rule that would leave no keyboard or mouse",
            "Move the rule for a keyboard or mouse?",
        ),
    }
}

pub fn change(device: &str, names: &[String]) -> Entry {
    tr(
        "@info {device} is a device name, {names} a list of device names, one per line",
        "After this change to the rule for “{device}”, no keyboard or mouse would keep working once this preset is applied and they are plugged in again. You may not be able to allow anything again from this computer.\n\nThese would stop working:\n{names}",
    )
    .with("device", device)
    .with("names", names_value(names))
}

pub fn preset_text_title() -> Entry {
    tr(
        "@title:window asks before saving the text of a preset that leaves no keyboard or mouse",
        "Save rules that stop every keyboard and mouse?",
    )
}

pub fn preset_text(names: &[String]) -> Entry {
    tr(
        "@info {names} is a list of device names, one per line",
        "With these rules no keyboard or mouse would keep working once this preset is applied and they are plugged in again. You may not be able to allow anything again from this computer.\n\nThese would stop working:\n{names}",
    )
    .with("names", names_value(names))
}

pub fn template_title() -> Entry {
    tr(
        "@title:window asks before writing a port template that leaves no keyboard or mouse",
        "Block a keyboard or mouse?",
    )
}

pub fn template(names: &[String]) -> Entry {
    tr(
        "@info {names} is a list of device names, one per line",
        "With this template the preset leaves no keyboard or mouse that is known to keep working. These would stop working once it is applied:\n{names}",
    )
    .with("names", names_value(names))
}

pub fn settle_title(restore: bool) -> Entry {
    if restore {
        tr(
            "@title:window asks before settling an interrupted change that leaves no keyboard or mouse",
            "Restore the old rules?",
        )
    } else {
        tr(
            "@title:window asks before settling an interrupted change that leaves no keyboard or mouse",
            "Finish the change?",
        )
    }
}

pub fn settle(names: &[String]) -> Entry {
    tr(
        "@info {names} is a list of device names, one per line",
        "No keyboard or mouse would work after the next restart. These would stop working:\n{names}",
    )
    .with("names", names_value(names))
}

pub fn next_restart() -> Entry {
    tr(
        "@info warns that no keyboard or mouse would work after the next restart",
        "No keyboard or mouse would work after the next restart.",
    )
}

pub fn apply(names: &[String]) -> Entry {
    tr(
        "@info {names} is a list of device names, one per line",
        "No keyboard or mouse would work after the change. These would stop working:\n{names}",
    )
    .with("names", names_value(names))
}

pub fn generate(names: &[String]) -> Entry {
    tr(
        "@info {names} is a list of device names, one per line",
        "No keyboard or mouse would work after the next restart. Tick your keyboard or mouse, or you could not use this computer. These would stop working:\n{names}",
    )
    .with("names", names_value(names))
}

/// One message of each of this file's variants, with values.
#[cfg(all(test, feature = "catalog"))]
pub fn samples() -> Vec<Message> {
    let names = || vec!["USB Keyboard".to_owned(), "USB Mouse".to_owned()];
    let device = || "USB Keyboard".to_owned();
    let mut all = Vec::new();
    for certainty in [Certainty::Certain, Certainty::Possible] {
        all.push(Message::LockoutBlockTitle(certainty));
        all.push(Message::LockoutBlockWhy {
            certainty,
            device: device(),
        });
        all.push(Message::LockoutBlock {
            certainty,
            device: device(),
            names: names(),
        });
        all.push(Message::LockoutDeleteTitle(certainty));
        all.push(Message::LockoutDeleteWhy {
            certainty,
            device: device(),
        });
        all.push(Message::LockoutDelete {
            certainty,
            device: device(),
            names: names(),
        });
    }
    for change in [
        RuleChange::Delete,
        RuleChange::Enable,
        RuleChange::Disable,
        RuleChange::Target,
        RuleChange::Move,
    ] {
        all.push(Message::LockoutChangeTitle(change));
    }
    all.push(Message::LockoutChange {
        device: device(),
        names: names(),
    });
    all.push(Message::LockoutPresetTextTitle);
    all.push(Message::LockoutPresetText { names: names() });
    all.push(Message::LockoutTemplateTitle);
    all.push(Message::LockoutTemplate { names: names() });
    all.push(Message::LockoutSettleTitle { restore: true });
    all.push(Message::LockoutSettleTitle { restore: false });
    all.push(Message::LockoutSettle { names: names() });
    all.push(Message::LockoutNextRestart);
    all.push(Message::LockoutApply { names: names() });
    all.push(Message::LockoutGenerate { names: names() });
    all
}
