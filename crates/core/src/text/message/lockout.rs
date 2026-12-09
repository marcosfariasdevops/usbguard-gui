//! The lock-out warnings: what blocking or removing something would leave without a keyboard or mouse.

use super::super::{Entry, Value, tr};
use super::RowText;
use super::pages::{Fixed, Page, app, devices, guide, ports_settings, presets};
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

/// A question asked before a change, finished: its title, what it says, the word of the button that makes the change,
/// and whether that change may leave no keyboard or mouse (`risky`), which a frontend shows as its toolkit shows a
/// destructive choice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    pub title: super::Message,
    pub text: super::Message,
    pub confirm: super::Message,
    pub risky: bool,
}

/// The word of the button that makes a change to a preset's rule anyway.
const fn change_anyway(action: Action, enabling: bool) -> presets::Fixed {
    match (action, enabling) {
        (Action::Delete, _) => presets::Fixed::DeleteAnyway,
        (Action::Enabled, true) => presets::Fixed::EnableAnyway,
        (Action::Enabled, false) => presets::Fixed::DisableAnyway,
        (Action::MoveUp | Action::MoveDown, _) => presets::Fixed::MoveAnyway,
        _ => presets::Fixed::ChangeAnyway,
    }
}

/// A question before a change that may leave no keyboard or mouse.
const fn risky(title: super::Message, text: super::Message, confirm: super::Message) -> Question {
    Question {
        title,
        text,
        confirm,
        risky: true,
    }
}

impl super::Message {
    /// The question before the edit `action` of a preset's rules, made although it would leave no keyboard or mouse:
    /// `enabling` is whether an [`Action::Enabled`] turns the rule on, `rule` how a sentence names the rule, and
    /// `names` the input devices that would stop working. The preset's whole text and a port's template are asked
    /// about as themselves, a rule by what is done to it.
    #[must_use]
    pub fn edit_lockout(
        action: Action,
        enabling: bool,
        rule: RowText,
        names: &[String],
    ) -> Question {
        let names = names.to_vec();
        let word = |fixed| Self::Fixed(Fixed::Presets(fixed));
        match action {
            Action::Text => risky(
                Self::LockoutPresetTextTitle,
                Self::LockoutPresetText { names },
                word(presets::Fixed::SaveAnyway),
            ),
            Action::PortTemplate => risky(
                Self::LockoutTemplateTitle,
                Self::LockoutTemplate { names },
                Self::Fixed(Fixed::PortsSettings(ports_settings::Fixed::WriteAnyway)),
            ),
            _ => risky(
                Self::lockout_change_title(action, enabling),
                Self::LockoutChange {
                    device: Box::new(rule),
                    names,
                },
                word(change_anyway(action, enabling)),
            ),
        }
    }

    /// The question before a Block of the device `device` names (how a sentence names it) that may leave no keyboard
    /// or mouse: `names` are the input devices that would stop working.
    #[must_use]
    pub fn block_lockout(certainty: Certainty, device: RowText, names: &[String]) -> Question {
        risky(
            Self::LockoutBlockTitle(certainty),
            Self::LockoutBlock {
                certainty,
                device: Box::new(device),
                names: names.to_vec(),
            },
            Self::Fixed(Fixed::Devices(devices::Fixed::BlockAnyway)),
        )
    }

    /// The question before deleting the rule `rule` names (how a sentence names it) from the policy, when that may
    /// leave no keyboard or mouse: `names` are the input devices that would stop working.
    #[must_use]
    pub fn delete_lockout(certainty: Certainty, rule: RowText, names: &[String]) -> Question {
        risky(
            Self::LockoutDeleteTitle(certainty),
            Self::LockoutDelete {
                certainty,
                device: Box::new(rule),
                names: names.to_vec(),
            },
            Self::Fixed(Fixed::Devices(devices::Fixed::DeleteAnyway)),
        )
    }

    /// The question before Locked, when it would leave no keyboard or mouse that keeps working: `names` are the input
    /// devices it would stop.
    #[must_use]
    pub fn lock_lockout(names: &[String]) -> Question {
        risky(
            Self::Fixed(Fixed::App(app::Fixed::LockedTitle)),
            Self::Page(Page::App(app::Page::Locked {
                names: names.to_vec(),
            })),
            Self::Fixed(Fixed::App(app::Fixed::LockAnyway)),
        )
    }

    /// The question before settling an interrupted change, by restoring the old rules (`restore`) or finishing it,
    /// when that would leave no keyboard or mouse: `names` are the input devices that would stop working.
    #[must_use]
    pub fn settle_lockout(restore: bool, names: &[String]) -> Question {
        risky(
            Self::LockoutSettleTitle { restore },
            Self::LockoutSettle {
                names: names.to_vec(),
            },
            Self::Fixed(Fixed::Guide(guide::Fixed::ContinueAnyway)),
        )
    }

    /// The question of Apply's review, before the live policy is moved to the preset named `preset`: it takes
    /// `prompts` password prompts, and `locked_out` when it would leave no keyboard or mouse, so its button says
    /// Apply anyway.
    #[must_use]
    pub fn apply_question(preset: String, prompts: usize, locked_out: bool) -> Question {
        let presets_page = |page| Self::Page(Page::Presets(page));
        Question {
            title: presets_page(presets::Page::ApplyTitle { preset }),
            text: presets_page(presets::Page::ApplyIntro {
                prompts: u64::try_from(prompts).unwrap_or(u64::MAX),
            }),
            confirm: Self::Fixed(Fixed::Presets(if locked_out {
                presets::Fixed::ApplyAnyway
            } else {
                presets::Fixed::Apply
            })),
            risky: locked_out,
        }
    }

    /// The title for a change to a preset's rule: by the rule editor's action and, for [`Action::Enabled`], whether it
    /// turns the rule on.
    #[must_use]
    pub const fn lockout_change_title(action: Action, enabling: bool) -> Self {
        Self::LockoutChangeTitle(RuleChange::of_action(action, enabling))
    }

    /// The warning in Apply's review when the preset would leave no keyboard or mouse: `lockout` is the review's
    /// (`Review::lockout`), the input devices that would stop working; `None` when it names none.
    #[must_use]
    pub fn apply_warning(lockout: Option<&[String]>) -> Option<Self> {
        lockout
            .filter(|names| !names.is_empty())
            .map(|names| Self::LockoutApply {
                names: names.to_vec(),
            })
    }

    /// The warning beside a way out of an interrupted change that would leave no keyboard or mouse after the next
    /// restart: `lockout` is the way's, the input devices that would stop working; `None` when it names none.
    #[must_use]
    pub fn settle_warning(lockout: Option<&[String]>) -> Option<Self> {
        lockout
            .filter(|names| !names.is_empty())
            .map(|_| Self::LockoutNextRestart)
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

pub fn block_why(certainty: Certainty, device: &RowText) -> Entry {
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
    .with("device", device.clone())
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

pub fn delete_why(certainty: Certainty, device: &RowText) -> Entry {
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
    .with("device", device.clone())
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

pub fn change(device: &RowText, names: &[String]) -> Entry {
    tr(
        "@info {device} is a device name, {names} a list of device names, one per line",
        "After this change to the rule for “{device}”, no keyboard or mouse would keep working once this preset is applied and they are plugged in again. You may not be able to allow anything again from this computer.\n\nThese would stop working:\n{names}",
    )
    .with("device", device.clone())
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
    let device = || Box::new(RowText::Own("USB Keyboard".to_owned()));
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

#[cfg(test)]
mod tests {
    use super::super::Message as Said;
    use super::*;

    fn rule() -> RowText {
        RowText::Own("the rule".to_owned())
    }

    fn keyboard() -> Vec<String> {
        vec!["USB Keyboard".to_owned()]
    }

    fn question(action: Action, enabling: bool) -> Question {
        Said::edit_lockout(action, enabling, rule(), &keyboard())
    }

    fn word(fixed: presets::Fixed) -> Said {
        Said::Fixed(Fixed::Presets(fixed))
    }

    #[test]
    fn a_change_to_a_rule_is_asked_about_by_what_is_done_to_it() {
        for (action, enabling, change, anyway) in [
            (
                Action::Delete,
                false,
                RuleChange::Delete,
                presets::Fixed::DeleteAnyway,
            ),
            (
                Action::Enabled,
                true,
                RuleChange::Enable,
                presets::Fixed::EnableAnyway,
            ),
            (
                Action::Enabled,
                false,
                RuleChange::Disable,
                presets::Fixed::DisableAnyway,
            ),
            (
                Action::Target,
                false,
                RuleChange::Target,
                presets::Fixed::ChangeAnyway,
            ),
            (
                Action::MoveUp,
                false,
                RuleChange::Move,
                presets::Fixed::MoveAnyway,
            ),
            (
                Action::MoveDown,
                false,
                RuleChange::Move,
                presets::Fixed::MoveAnyway,
            ),
            (
                Action::Add,
                false,
                RuleChange::Move,
                presets::Fixed::ChangeAnyway,
            ),
        ] {
            assert_eq!(
                question(action, enabling),
                Question {
                    title: Said::LockoutChangeTitle(change),
                    text: Said::LockoutChange {
                        device: Box::new(rule()),
                        names: keyboard(),
                    },
                    confirm: word(anyway),
                    risky: true,
                },
                "{action:?}"
            );
        }
    }

    #[test]
    fn the_whole_text_and_a_ports_template_are_asked_about_as_themselves() {
        let names = || vec!["USB Keyboard".to_owned()];
        assert_eq!(
            question(Action::Text, false),
            Question {
                title: Said::LockoutPresetTextTitle,
                text: Said::LockoutPresetText { names: names() },
                confirm: word(presets::Fixed::SaveAnyway),
                risky: true,
            }
        );
        assert_eq!(
            question(Action::PortTemplate, false),
            Question {
                title: Said::LockoutTemplateTitle,
                text: Said::LockoutTemplate { names: names() },
                confirm: Said::Fixed(Fixed::PortsSettings(ports_settings::Fixed::WriteAnyway)),
                risky: true,
            }
        );
    }

    #[test]
    fn a_block_a_delete_and_locked_are_asked_with_the_device_and_what_would_stop() {
        let device = || RowText::Own("USB Keyboard".to_owned());
        assert_eq!(
            Said::block_lockout(Certainty::Possible, device(), &keyboard()),
            Question {
                title: Said::LockoutBlockTitle(Certainty::Possible),
                text: Said::LockoutBlock {
                    certainty: Certainty::Possible,
                    device: Box::new(device()),
                    names: keyboard(),
                },
                confirm: Said::Fixed(Fixed::Devices(devices::Fixed::BlockAnyway)),
                risky: true,
            }
        );
        assert_eq!(
            Said::delete_lockout(Certainty::Certain, rule(), &keyboard()),
            Question {
                title: Said::LockoutDeleteTitle(Certainty::Certain),
                text: Said::LockoutDelete {
                    certainty: Certainty::Certain,
                    device: Box::new(rule()),
                    names: keyboard(),
                },
                confirm: Said::Fixed(Fixed::Devices(devices::Fixed::DeleteAnyway)),
                risky: true,
            }
        );
        assert_eq!(
            Said::lock_lockout(&keyboard()),
            Question {
                title: Said::Fixed(Fixed::App(app::Fixed::LockedTitle)),
                text: Said::Page(Page::App(app::Page::Locked { names: keyboard() })),
                confirm: Said::Fixed(Fixed::App(app::Fixed::LockAnyway)),
                risky: true,
            }
        );
    }

    #[test]
    fn a_way_out_of_an_interrupted_change_is_asked_about_by_which_way_it_is() {
        for restore in [true, false] {
            assert_eq!(
                Said::settle_lockout(restore, &keyboard()),
                Question {
                    title: Said::LockoutSettleTitle { restore },
                    text: Said::LockoutSettle { names: keyboard() },
                    confirm: Said::Fixed(Fixed::Guide(guide::Fixed::ContinueAnyway)),
                    risky: true,
                }
            );
        }
    }

    #[test]
    fn apply_says_apply_anyway_only_when_it_would_leave_no_keyboard_or_mouse() {
        let asked = |locked_out| Said::apply_question("Desk".to_owned(), 2, locked_out);
        assert_eq!(
            asked(false),
            Question {
                title: Said::Page(Page::Presets(presets::Page::ApplyTitle {
                    preset: "Desk".to_owned()
                })),
                text: Said::Page(Page::Presets(presets::Page::ApplyIntro { prompts: 2 })),
                confirm: word(presets::Fixed::Apply),
                risky: false,
            }
        );
        let anyway = asked(true);
        assert_eq!(anyway.confirm, word(presets::Fixed::ApplyAnyway));
        assert!(anyway.risky);
    }

    #[test]
    fn a_review_warns_only_when_it_names_a_device_that_would_stop() {
        let names = keyboard();
        assert_eq!(
            Said::apply_warning(Some(&names)),
            Some(Said::LockoutApply { names: keyboard() })
        );
        assert_eq!(
            Said::settle_warning(Some(&names)),
            Some(Said::LockoutNextRestart)
        );
        for none in [None, Some(&[][..])] {
            assert_eq!(Said::apply_warning(none), None);
            assert_eq!(Said::settle_warning(none), None);
        }
    }
}
