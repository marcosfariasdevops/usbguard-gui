//! The lock-out warnings: what blocking or removing something would leave without a keyboard or mouse.

use super::super::{Entry, Value, tr};
use crate::guard::Certainty;

#[cfg(test)]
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
    /// The change an edit of the rule editor is, by its action (`delete`, `enabled`, `target`, `moveUp`, `moveDown`,
    /// ...) and, for `enabled`, whether the rule is turned on.
    #[must_use]
    pub fn of_action(action: &str, enabling: bool) -> Self {
        match (action, enabling) {
            ("delete", _) => Self::Delete,
            ("enabled", true) => Self::Enable,
            ("enabled", false) => Self::Disable,
            ("target", _) => Self::Target,
            _ => Self::Move,
        }
    }
}

impl super::Message {
    /// The title for a change to a preset's rule: by the rule editor's action and, for `enabled`, whether it turns the rule on.
    #[must_use]
    pub fn lockout_change_title(action: &str, enabling: bool) -> Self {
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
            "Block the Only Keyboard or Mouse?",
        ),
        Certainty::Possible => tr(
            "@title:window asks before blocking a keyboard or mouse that may be the only one",
            "Block a Keyboard or Mouse?",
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
            "Delete the Rule for Your Only Keyboard or Mouse?",
        ),
        Certainty::Possible => tr(
            "@title:window asks before deleting the rule of a keyboard or mouse that may be the only one",
            "Delete the Rule for a Keyboard or Mouse?",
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
    let context = "@title:window asks before a change to a preset's rule that would leave no keyboard or mouse";
    match change {
        RuleChange::Delete => tr(context, "Delete the Rule for a Keyboard or Mouse?"),
        RuleChange::Enable => tr(context, "Enable the Rule for a Keyboard or Mouse?"),
        RuleChange::Disable => tr(context, "Disable the Rule for a Keyboard or Mouse?"),
        RuleChange::Target => tr(context, "Stop a Keyboard or Mouse?"),
        RuleChange::Move => tr(context, "Move the Rule for a Keyboard or Mouse?"),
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
        "Save Rules That Stop Every Keyboard and Mouse?",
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
        "Block a Keyboard or Mouse?",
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
    let context =
        "@title:window asks before settling an interrupted change that leaves no keyboard or mouse";
    if restore {
        tr(context, "Restore the Old Rules?")
    } else {
        tr(context, "Finish the Change?")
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
#[cfg(test)]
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
