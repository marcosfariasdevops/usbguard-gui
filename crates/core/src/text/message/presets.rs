//! Errors and outcomes of the presets: applying, saving, importing, exporting, the store, damaged files, the rule editor.
//!
//! Each message is made from the core value that says what happened ([`Message::library_error`] and the others
//! below), so a frontend hands the typed result over and shows the sentence.

use std::path::Path;

use super::super::{Entry, tr, trn};
use super::Message;
use super::outcomes::{Fault, shown};
use super::pages::presets::{Page as PresetsPage, PresetFacts};
use crate::active::Failure as ApplyFailure;
use crate::daemon::Error as DaemonError;
use crate::editor::EditError;
use crate::first_run::Failure as ChangeFailure;
use crate::presets::{Error, ImportError, ListRow, MAX_PRESETS, NameProblem, StoreError};
use crate::store::Problem;

/// A count as the number that picks a plural form.
fn number(count: usize) -> u64 {
    u64::try_from(count).unwrap_or(u64::MAX)
}

impl Message {
    /// Why a change to the presets was not made.
    #[must_use]
    pub fn library_error(error: &Error) -> Self {
        match error {
            Error::Name(_) => Self::NameUnusable,
            Error::NotFound => Self::PresetGone,
            Error::Unwritable(_) => Self::ChangeNotSaved {
                detail: Self::explain_fault(Fault::FileUnwritable),
            },
            Error::Unparsed(count) => Self::ExportUnparsed { count: *count },
        }
    }

    /// Why a change through the helper's store (a password prompt) did not happen.
    #[must_use]
    pub fn helper_failure(error: &DaemonError) -> Self {
        let DaemonError::Refused(message) = error else {
            return match error {
                DaemonError::NotAuthorized => Self::PasswordRefused,
                DaemonError::NotRunning | DaemonError::NotReady => Self::StoreNoHelper,
                other => Self::ChangeNotMade {
                    detail: Self::explain(other),
                },
            };
        };
        match StoreError::key_of(message) {
            "unsafeStore" => Self::StoreUnsafe,
            "damaged" => Self::StoreDamaged,
            "nameDiffers" | "changed" => Self::StoreChanged,
            "full" => Self::StoreFull { limit: MAX_PRESETS },
            "invalidRules" => Self::StoreInvalidRules {
                detail: Self::explain_fault(Fault::RuleNotValid),
            },
            "invalidId" => Self::StoreInvalidId,
            "notFound" => Self::PresetGone,
            "unwritable" => Self::ChangeNotSaved {
                detail: Self::explain_fault(Fault::FileUnwritable),
            },
            "emptyName" | "invalidName" | "nameTaken" => Self::NameUnusable,
            _ => Self::ChangeNotMade {
                detail: Self::explain(error),
            },
        }
    }

    /// Why the saved presets cannot be read.
    #[must_use]
    pub fn store_unreadable() -> Self {
        Self::StoreUnreadable {
            detail: Self::explain_fault(Fault::FileUnreadable),
        }
    }

    /// Why a file was not imported as a preset.
    #[must_use]
    pub fn import_error(error: &ImportError) -> Self {
        match error {
            ImportError::Unreadable(_) => Self::ImportUnreadable {
                detail: Self::explain_fault(Fault::FileUnreadable),
            },
            ImportError::NotRegular => Self::ImportNotRegular,
            ImportError::TooLarge => Self::ImportTooLarge,
            ImportError::TooManyRules => Self::ImportTooManyRules,
            ImportError::NotUtf8 | ImportError::Nul => Self::ImportNotText,
            ImportError::Invalid(_) => Self::ImportInvalidRule {
                detail: Self::explain_fault(Fault::RuleNotValid),
            },
            ImportError::Preset(_) => Self::ImportNotSaved {
                detail: Self::explain_fault(Fault::FileUnwritable),
            },
        }
    }

    /// Why a preset could not be made from the connected devices.
    #[must_use]
    pub fn devices_failure(failure: &ChangeFailure) -> Self {
        match failure {
            ChangeFailure::Daemon {
                error: DaemonError::NotAuthorized,
                ..
            } => Self::DevicesDenied,
            ChangeFailure::Daemon {
                error: DaemonError::NotRunning | DaemonError::NotReady,
                ..
            } => Self::DevicesNotRunning,
            _ => Self::ChangeNotMade {
                detail: failure.detail(),
            },
        }
    }

    /// Why a preset was not reviewed or not applied, before anything was written; `None` for a lock-out, which has its
    /// own warning.
    #[must_use]
    pub fn review_failure(failure: &ApplyFailure) -> Option<Self> {
        let change = match failure {
            ApplyFailure::NotFound => return Some(Self::PresetGone),
            ApplyFailure::Unparsed(count) => return Some(Self::ApplyUnparsed { count: *count }),
            ApplyFailure::Paused => return Some(Self::ApplyPaused),
            ApplyFailure::Change(change) => change,
        };
        Some(match change {
            ChangeFailure::Lockout(_) => return None,
            ChangeFailure::Pending => Self::ApplyPending,
            ChangeFailure::Rejected { rule, .. } => Self::ApplyRejected {
                rule: rule.clone(),
                detail: Self::explain_fault(Fault::Refused),
            },
            ChangeFailure::Daemon {
                error: DaemonError::NotAuthorized,
                ..
            } => Self::PasswordRefused,
            ChangeFailure::Daemon {
                error: DaemonError::NotRunning | DaemonError::NotReady,
                ..
            } => Self::ApplyNotRunning,
            _ => Self::ApplyFailed {
                detail: change.detail(),
            },
        })
    }

    /// Why an apply failed, or stopped half way (`unfinished`); `None` for a lock-out.
    #[must_use]
    pub fn apply_failure(failure: &ApplyFailure) -> Option<Self> {
        if !failure.unfinished() {
            return Self::review_failure(failure);
        }
        Some(match failure.rejected_rule() {
            rule if rule.is_empty() => Self::ApplyHalfWay,
            rule => Self::ApplyRejectedHalfWay {
                rule,
                detail: failure.detail(),
            },
        })
    }

    /// Why a rule or a text was not saved in a preset; `None` for a lock-out. `text`: the whole text of the preset was
    /// being saved, not one rule.
    #[must_use]
    pub fn edit_error(error: &EditError, text: bool) -> Option<Self> {
        Some(match error {
            EditError::Lockout { .. } => return None,
            EditError::NotFound => Self::PresetGone,
            EditError::Changed if text => Self::TextChanged,
            EditError::Changed => Self::PresetChanged,
            EditError::AtEdge => Self::RuleAtEdge,
            EditError::Gone => Self::AddedDeviceGone,
            EditError::TooLarge => Self::PresetTooLarge,
            EditError::TooManyRules => Self::PresetTooManyRules,
            EditError::Unwritable(_) => Self::ChangeNotSaved {
                detail: Self::explain_fault(Fault::FileUnwritable),
            },
            EditError::Invalid(_) if text => Self::TextInvalidRule,
            EditError::Nul => Self::TextNul,
            EditError::Empty => Self::RuleEmpty,
            EditError::NotOneRule => Self::RuleNotOne,
            EditError::Invalid(_) => Self::RuleInvalid,
            EditError::NotDeciding => Self::RuleNotDeciding,
        })
    }

    /// What saving a preset's rule text says once it went through; `active`: it is the active preset, whose
    /// rules `USBGuard` takes when it is applied again.
    #[must_use]
    pub const fn text_saved(active: bool) -> Self {
        use super::pages::{Fixed, presets};
        Self::Fixed(Fixed::Presets(if active {
            presets::Fixed::SavedActive
        } else {
            presets::Fixed::SavedInactive
        }))
    }

    /// What writing a port's template into the active preset says once it went through; `preset` is the preset's
    /// name.
    #[must_use]
    pub const fn template_written(preset: String) -> Self {
        use super::pages::{Page, ports_settings};
        Self::Page(Page::PortsSettings(ports_settings::Page::TemplateWritten {
            preset,
        }))
    }

    /// Why a port's template was not written into the active preset; `None` for a lock-out, which is asked about.
    #[must_use]
    pub fn template_error(error: &EditError) -> Option<Self> {
        use super::pages::{Page, ports_settings};
        let reason = Box::new(Self::edit_error(error, false)?);
        Some(Self::Page(Page::PortsSettings(
            ports_settings::Page::TemplateNotWritten { reason },
        )))
    }

    /// The accessible name of a preset's row in the list: its name and what it holds, or, for a file that cannot be
    /// used, that it cannot ([`Message::preset_row`] says why).
    #[must_use]
    pub fn preset_accessible(row: &ListRow) -> Self {
        Self::Page(super::pages::Page::Presets(if row.damaged() {
            PresetsPage::UnusableFile {
                path: row.name.clone(),
            }
        } else {
            PresetsPage::PresetAccessible {
                preset: row.name.clone(),
                summary: Self::preset_summary(row, row.active).into(),
            }
        }))
    }

    /// What a row of the list of presets says under its name: what the preset holds and how it stands, or why
    /// its file is not used. That it is the active one is said at the end of its row, so here only that it was modified.
    #[must_use]
    pub fn preset_row(row: &ListRow) -> Self {
        Self::preset_summary(row, row.active && row.modified)
    }

    /// What the preset of `row` holds and how it stands, or why its file is not used; `active`: say so too.
    fn preset_summary(row: &ListRow, active: bool) -> Self {
        row.damage.as_ref().map_or_else(
            || {
                Self::Page(super::pages::Page::Presets(PresetsPage::Summary(
                    PresetFacts {
                        active,
                        modified: row.modified,
                        unsaved: row.unsaved,
                        saved: row.saved,
                        not_reviewed: row.not_reviewed,
                        rules: number(row.rule_count),
                        broad: number(row.broad_count),
                        disabled: number(row.disabled_count),
                        unreadable: number(row.unreadable_lines),
                    },
                )))
            },
            |problem| Self::damaged_preset(problem, row.saved),
        )
    }

    /// Why a preset file cannot be used; `saved`: it is a file of the helper's store.
    #[must_use]
    pub fn damaged_preset(problem: &Problem, saved: bool) -> Self {
        let detail = Self::explain_fault(Fault::from(problem));
        match (problem, saved) {
            (Problem::Newer(_), true) => Self::DamagedSavedNewer,
            (Problem::Newer(_), false) => Self::DamagedNewer,
            (_, true) => Self::DamagedSavedUnreadable { detail },
            (_, false) => Self::DamagedUnreadable { detail },
        }
    }

    /// Why the presets directory as a whole is not usable; `path` is the directory.
    #[must_use]
    pub fn directory_problem(problem: &Problem, path: Option<&Path>) -> Self {
        let detail = Self::explain_fault(Fault::from(problem));
        match problem {
            Problem::Unwritable(_) => Self::PresetsUnwritable { detail },
            _ => Self::PresetsUnlistable {
                path: shown(path),
                detail,
            },
        }
    }

    /// Why a name cannot be used, said beside the field; `None` for a blank one, which says nothing yet.
    #[must_use]
    pub const fn name_problem(problem: NameProblem) -> Option<Self> {
        match problem {
            NameProblem::Empty => None,
            NameProblem::Invalid => Some(Self::PresetNameInvalid),
            NameProblem::Taken => Some(Self::PresetNameTaken),
        }
    }
}

pub(super) fn preset_gone() -> Entry {
    tr("@info", "That preset no longer exists.")
}

pub(super) fn password_refused() -> Entry {
    tr(
        "@info",
        "Nothing was changed: the password prompt was refused or cancelled.",
    )
}

pub(super) fn change_not_made(detail: &str) -> Entry {
    tr(
        "@info {detail} is the reason, a clause",
        "The change was not made: {detail}",
    )
    .with("detail", detail)
}

pub(super) fn change_not_saved(detail: &str) -> Entry {
    tr(
        "@info {detail} is the reason, a clause",
        "The change was not saved: {detail}",
    )
    .with("detail", detail)
}

pub(super) fn preset_too_large() -> Entry {
    tr("@info", "Not saved: a preset holds at most 1 MiB of rules.")
}

pub(super) fn preset_too_many_rules() -> Entry {
    tr("@info", "Not saved: a preset holds at most 10 000 rules.")
}

pub(super) fn apply_paused() -> Entry {
    tr(
        "@info",
        "Not applied: USB protection is paused. End Paused first, then apply the preset.",
    )
}

pub(super) fn apply_unparsed(count: usize) -> Entry {
    trn(
        "@info {count} is the number of lines that are not understood",
        "Not applied: {count} line of this preset is not understood. Fix or remove it first.",
        "Not applied: {count} lines of this preset are not understood. Fix or remove them first.",
        number(count),
    )
}

pub(super) fn apply_not_saved() -> Entry {
    tr(
        "@info",
        "Not applied: this preset is not saved yet. Save it first.",
    )
}

pub(super) fn apply_not_running() -> Entry {
    tr("@info", "Not applied: the USBGuard service is not running.")
}

pub(super) fn apply_pending() -> Entry {
    tr(
        "@info",
        "Not applied: an earlier change to the rules is unfinished. Settle it first.",
    )
}

pub(super) fn apply_rejected(rule: &str, detail: &str) -> Entry {
    tr("@info {rule} is a rule, {detail} USBGuard's reason", "USBGuard did not take the rule “{rule}”: {detail}. Nothing was changed. Fix the rule in the preset, then apply it again.").with("rule", rule).with("detail", detail)
}

pub(super) fn apply_failed(detail: &str) -> Entry {
    tr(
        "@info {detail} is the reason, a clause",
        "Not applied: {detail}",
    )
    .with("detail", detail)
}

pub(super) fn applied(preset: &str) -> Entry {
    tr(
        "@info {preset} is the name of a preset",
        "“{preset}” is applied: USBGuard has its rules, and the connected devices follow them.",
    )
    .with("preset", preset)
}

pub(super) fn apply_rejected_half_way(rule: &str, detail: &str) -> Entry {
    tr("@info {rule} is a rule, {detail} USBGuard's reason", "USBGuard did not take the rule “{rule}”: {detail}. The change stopped half way; settle it on the page that follows, then fix the rule in the preset.").with("rule", rule).with("detail", detail)
}

pub(super) fn apply_half_way() -> Entry {
    tr(
        "@info",
        "The change stopped half way. The rules USBGuard has now are kept safe; settle the change on the page that follows.",
    )
}

pub(super) fn preset_saved_into(preset: &str) -> Entry {
    tr(
        "@info {preset} is the name of a preset",
        "“{preset}” now holds the rules USBGuard has.",
    )
    .with("preset", preset)
}

pub(super) fn preset_saved_as_active(preset: &str) -> Entry {
    tr(
        "@info {preset} is the name of a preset",
        "“{preset}” holds the rules USBGuard has and is the active preset.",
    )
    .with("preset", preset)
}

pub(super) fn store_no_helper() -> Entry {
    tr(
        "@info",
        "Nothing was changed: the helper that keeps the saved presets is not running.",
    )
}

pub(super) fn store_unsafe() -> Entry {
    tr(
        "@info",
        "Nothing was changed: the folder of the saved presets is not safe (not owned by the system, or open to other users). An administrator has to fix it.",
    )
}

pub(super) fn store_damaged() -> Entry {
    tr(
        "@info",
        "Nothing was changed: the saved copy of this preset cannot be read.",
    )
}

pub(super) fn store_changed() -> Entry {
    tr(
        "@info",
        "Nothing was changed: the saved presets changed while the password prompt was open. Look at the list again, then try once more.",
    )
}

pub(super) fn store_full(limit: usize) -> Entry {
    tr(
        "@info {limit} is the most saved presets there can be",
        "Not saved: there are already {limit} saved presets. Delete one first.",
    )
    .with("limit", limit.to_string())
}

pub(super) fn store_invalid_rules(detail: &str) -> Entry {
    tr(
        "@info {detail} is the reason, a clause",
        "Not saved: a line of this preset is not a rule USBGuard reads ({detail}). Fix it first.",
    )
    .with("detail", detail)
}

pub(super) fn store_invalid_id() -> Entry {
    tr(
        "@info",
        "Not saved: the preset's file name cannot be used for a saved preset.",
    )
}

pub(super) fn store_unreadable(detail: &str) -> Entry {
    tr(
        "@info {detail} is the reason, a clause",
        "The saved presets cannot be read: {detail}",
    )
    .with("detail", detail)
}

pub(super) fn import_invalid_rule(detail: &str) -> Entry {
    tr(
        "@info {detail} is the rule parser's message, naming the line, column and word",
        "Not imported: the file has a line that is not a rule: {detail}",
    )
    .with("detail", detail)
}

pub(super) fn import_too_large() -> Entry {
    tr(
        "@info",
        "Not imported: the file is over 1 MiB. A preset holds at most 1 MiB of rules.",
    )
}

pub(super) fn import_too_many_rules() -> Entry {
    tr(
        "@info",
        "Not imported: the file has more than 10 000 rules.",
    )
}

pub(super) fn import_not_text() -> Entry {
    tr(
        "@info",
        "Not imported: the file is not text in USBGuard's rule language.",
    )
}

pub(super) fn import_not_regular() -> Entry {
    tr(
        "@info",
        "Not imported: only a regular file can be imported, not a folder, a pipe or a device.",
    )
}

pub(super) fn import_unreadable(detail: &str) -> Entry {
    tr(
        "@info {detail} is the reason, a clause",
        "Not imported: the file cannot be read: {detail}",
    )
    .with("detail", detail)
}

pub(super) fn import_not_saved(detail: &str) -> Entry {
    tr(
        "@info {detail} is the reason, a clause",
        "Not imported: the preset cannot be saved: {detail}",
    )
    .with("detail", detail)
}

pub(super) fn imported(preset: &str) -> Entry {
    tr(
        "@info {preset} is the name of a preset",
        "Imported as “{preset}”. Nothing is applied: Apply shows what would change first.",
    )
    .with("preset", preset)
}

pub(super) fn exported(preset: &str) -> Entry {
    tr(
        "@info {preset} is the name of a preset",
        "“{preset}” is exported as a USBGuard rule file.",
    )
    .with("preset", preset)
}

pub(super) fn generated(preset: &str) -> Entry {
    tr("@info {preset} is the name of a preset", "Preset “{preset}” allows the devices that are allowed now. The rules USBGuard has now are unchanged.").with("preset", preset)
}

pub(super) fn preset_saved(preset: &str) -> Entry {
    tr(
        "@info {preset} is the name of a preset",
        "“{preset}” is saved. Only a password can change it now.",
    )
    .with("preset", preset)
}

pub(super) fn presets_saved(count: usize) -> Entry {
    trn(
        "@info {count} is the number of presets",
        "{count} preset is saved.",
        "{count} presets are saved.",
        number(count),
    )
}

pub(super) fn export_unparsed(count: usize) -> Entry {
    trn(
        "@info {count} is the number of lines that are not understood",
        "Not exported: {count} line of this preset is not understood, so the file would not be rules USBGuard reads. Fix or remove it first.",
        "Not exported: {count} lines of this preset are not understood, so the file would not be rules USBGuard reads. Fix or remove them first.",
        number(count),
    )
}

pub(super) fn devices_denied() -> Entry {
    tr(
        "@info",
        "The connected devices cannot be read: the system refused to show them.",
    )
}

pub(super) fn devices_not_running() -> Entry {
    tr(
        "@info",
        "The connected devices cannot be read: the USBGuard service is not running.",
    )
}

pub(super) fn name_unusable() -> Entry {
    tr("@info", "That name cannot be used. Choose another.")
}

pub(super) fn damaged_saved_newer() -> Entry {
    tr(
        "@info",
        "This saved preset was saved by a newer version of the app. It is not used. Delete it here (asks for your password) or an administrator repairs it.",
    )
}

pub(super) fn damaged_saved_unreadable(detail: &str) -> Entry {
    tr("@info {detail} is the reason, a clause", "This saved preset cannot be read ({detail}). It is not used. Delete it here (asks for your password) or an administrator repairs it.").with("detail", detail)
}

pub(super) fn damaged_newer() -> Entry {
    tr(
        "@info",
        "This preset was saved by a newer version of the app. It is left as it is and not used.",
    )
}

pub(super) fn damaged_unreadable(detail: &str) -> Entry {
    tr("@info {detail} is the reason, a clause", "This preset file cannot be read ({detail}). It is left as it is and not used. Fix or remove the file to see it here again.").with("detail", detail)
}

pub(super) fn presets_unwritable(detail: &str) -> Entry {
    tr(
        "@info {detail} is the reason, a clause",
        "Presets cannot be saved: {detail}",
    )
    .with("detail", detail)
}

pub(super) fn presets_unlistable(path: &str, detail: &str) -> Entry {
    tr(
        "@info {path} is a folder path, {detail} the reason, a clause",
        "The presets in {path} cannot be listed ({detail}). Nothing there is changed.",
    )
    .with("path", path)
    .with("detail", detail)
}

pub(super) fn preset_name_taken() -> Entry {
    tr("@info", "Another preset already has this name.")
}

pub(super) fn preset_name_invalid() -> Entry {
    tr(
        "@info",
        "A name has at most 100 characters, single spaces between words, and no line breaks, invisible characters, double quotes or parentheses.",
    )
}

pub(super) fn rule_empty() -> Entry {
    tr("@info", "Type a rule.")
}

pub(super) fn rule_not_one() -> Entry {
    tr("@info", "Type one rule, on one line.")
}

pub(super) fn rule_invalid() -> Entry {
    tr("@info", "This is not a rule.")
}

pub(super) fn rule_not_deciding() -> Entry {
    tr(
        "@info",
        "A rule in a preset starts with allow, block or reject.",
    )
}

pub(super) fn preset_changed() -> Entry {
    tr(
        "@info",
        "The preset changed while the list was open, so nothing was changed. The list is up to date now; try again.",
    )
}

pub(super) fn rule_at_edge() -> Entry {
    tr("@info", "The rule cannot move further.")
}

pub(super) fn device_gone() -> Entry {
    tr(
        "@info",
        "That device is no longer connected. Nothing was added.",
    )
}

pub(super) fn text_invalid_rule() -> Entry {
    tr("@info", "Not saved: a line of the text is not a rule.")
}

pub(super) fn text_nul() -> Entry {
    tr(
        "@info",
        "Not saved: the text holds a NUL character, which rule text cannot have.",
    )
}

pub(super) fn text_changed() -> Entry {
    tr(
        "@info",
        "The preset changed elsewhere while this text was open, so it was not saved. Discard your changes to see the preset as it is now.",
    )
}

/// One message of each of this file's variants, with values.
#[cfg(all(test, feature = "catalog"))]
pub fn samples() -> Vec<Message> {
    let mut all = vec![
        Message::PresetGone,
        Message::PasswordRefused,
        Message::ChangeNotMade {
            detail: "it failed".into(),
        },
        Message::ChangeNotSaved {
            detail: "it failed".into(),
        },
        Message::PresetTooLarge,
        Message::PresetTooManyRules,
        Message::ApplyPaused,
        Message::ApplyUnparsed { count: 2 },
        Message::ApplyNotSaved,
        Message::ApplyNotRunning,
        Message::ApplyPending,
        Message::ApplyRejected {
            rule: "block id 1234:5678".into(),
            detail: "it failed".into(),
        },
        Message::ApplyFailed {
            detail: "it failed".into(),
        },
        Message::Applied {
            preset: "Home dock".into(),
        },
        Message::ApplyRejectedHalfWay {
            rule: "block id 1234:5678".into(),
            detail: "it failed".into(),
        },
        Message::ApplyHalfWay,
        Message::PresetSavedInto {
            preset: "Home dock".into(),
        },
        Message::PresetSavedAsActive {
            preset: "Home dock".into(),
        },
        Message::StoreNoHelper,
        Message::StoreUnsafe,
        Message::StoreDamaged,
        Message::StoreChanged,
        Message::StoreFull { limit: 100 },
        Message::StoreInvalidRules {
            detail: "it failed".into(),
        },
        Message::StoreInvalidId,
        Message::StoreUnreadable {
            detail: "it failed".into(),
        },
        Message::ImportInvalidRule {
            detail: "it failed".into(),
        },
        Message::ImportTooLarge,
        Message::ImportTooManyRules,
        Message::ImportNotText,
        Message::ImportNotRegular,
        Message::ImportUnreadable {
            detail: "it failed".into(),
        },
        Message::ImportNotSaved {
            detail: "it failed".into(),
        },
    ];
    all.extend(more_samples());
    all
}

/// The rest of them.
#[cfg(all(test, feature = "catalog"))]
fn more_samples() -> Vec<Message> {
    vec![
        Message::Imported {
            preset: "Home dock".into(),
        },
        Message::Exported {
            preset: "Home dock".into(),
        },
        Message::Generated {
            preset: "Home dock".into(),
        },
        Message::PresetSaved {
            preset: "Home dock".into(),
        },
        Message::PresetsSaved { count: 2 },
        Message::ExportUnparsed { count: 2 },
        Message::DevicesDenied,
        Message::DevicesNotRunning,
        Message::NameUnusable,
        Message::DamagedSavedNewer,
        Message::DamagedSavedUnreadable {
            detail: "it failed".into(),
        },
        Message::DamagedNewer,
        Message::DamagedUnreadable {
            detail: "it failed".into(),
        },
        Message::PresetsUnwritable {
            detail: "it failed".into(),
        },
        Message::PresetsUnlistable {
            path: "/home/me/.local/share".into(),
            detail: "it failed".into(),
        },
        Message::PresetNameTaken,
        Message::PresetNameInvalid,
        Message::RuleEmpty,
        Message::RuleNotOne,
        Message::RuleInvalid,
        Message::RuleNotDeciding,
        Message::PresetChanged,
        Message::RuleAtEdge,
        Message::AddedDeviceGone,
        Message::TextInvalidRule,
        Message::TextNul,
        Message::TextChanged,
    ]
}

#[cfg(all(test, feature = "catalog"))]
mod tests {
    use super::*;

    #[test]
    fn the_helper_says_what_the_store_refused() {
        let refused = |why: &str| Message::helper_failure(&DaemonError::Refused(why.to_owned()));
        assert_eq!(refused("unsafeStore: not owned"), Message::StoreUnsafe);
        assert_eq!(refused("changed: "), Message::StoreChanged);
        assert_eq!(refused("nameTaken: "), Message::NameUnusable);
        assert_eq!(
            refused("invalidRules: line 2"),
            Message::StoreInvalidRules {
                detail: "the rule is not one USBGuard reads".into()
            }
        );
        assert_eq!(
            Message::helper_failure(&DaemonError::NotAuthorized),
            Message::PasswordRefused
        );
    }

    #[test]
    fn a_row_of_the_presets_says_what_it_holds_or_why_it_is_not_used() {
        use crate::presets::{ApplyOffer, ListRow};
        use crate::text::Text;
        let row = ListRow {
            id: "home".into(),
            name: "Home".into(),
            rule_count: 4,
            unreadable_lines: 0,
            disabled_count: 1,
            broad_count: 2,
            damage: None,
            saved: true,
            unsaved: true,
            active: true,
            modified: true,
            not_reviewed: true,
            apply: ApplyOffer::default(),
            can_export: true,
            can_discard: true,
        };
        let said = |row: &ListRow| Text::english().show(&Message::preset_row(row)).text;
        assert_eq!(
            said(&row),
            "Active, modified · Unsaved changes · Not reviewed · 4 rules · 2 broad rules · 1 rule disabled"
        );
        assert_eq!(
            Message::export_hint(&row),
            Message::Fixed(crate::text::pages::Fixed::Presets(
                crate::text::pages::presets::Fixed::ExportHint
            ))
        );
        let accessible =
            |row: &ListRow| Text::english().show(&Message::preset_accessible(row)).text;
        assert!(
            accessible(&row).starts_with("Preset "),
            "{}",
            accessible(&row)
        );
        assert!(
            accessible(&row).ends_with("1 rule disabled"),
            "{}",
            accessible(&row)
        );
        let damaged = ListRow {
            damage: Some(Problem::Newer(9)),
            can_export: false,
            ..row
        };
        assert_eq!(
            Message::export_hint(&damaged),
            Message::Fixed(crate::text::pages::Fixed::Presets(
                crate::text::pages::presets::Fixed::NotUnderstood
            ))
        );
        assert_eq!(
            Message::preset_row(&damaged),
            Message::damaged_preset(&Problem::Newer(9), true)
        );
        assert!(!accessible(&damaged).starts_with("Preset "));
    }

    #[test]
    fn a_lockout_has_a_warning_of_its_own() {
        assert_eq!(
            Message::review_failure(&ApplyFailure::Change(ChangeFailure::Lockout(Vec::new()))),
            None
        );
    }

    #[test]
    fn the_same_error_reads_by_where_it_happened() {
        assert_eq!(
            Message::edit_error(&EditError::Changed, true),
            Some(Message::TextChanged)
        );
        assert_eq!(
            Message::edit_error(&EditError::Changed, false),
            Some(Message::PresetChanged)
        );
    }

    #[test]
    fn a_saved_text_says_whether_the_rules_in_use_follow_it() {
        let said = |active| {
            crate::text::Text::english()
                .show(&Message::text_saved(active))
                .text
        };
        assert_eq!(
            said(true),
            "Saved. USBGuard's rules change when the preset is applied."
        );
        assert_eq!(
            said(false),
            "Saved in the preset. USBGuard's rules do not change."
        );
    }

    #[test]
    fn an_unfinished_apply_names_the_rule_it_stopped_at() {
        let failure = ApplyFailure::Change(ChangeFailure::Rejected {
            rule: "block".into(),
            reason: "no".into(),
            unfinished: true,
        });
        assert_eq!(
            Message::apply_failure(&failure),
            Some(Message::ApplyRejectedHalfWay {
                rule: "block".into(),
                detail: "USBGuard refused it".into()
            })
        );
        assert_eq!(
            Message::review_failure(&failure),
            Some(Message::ApplyRejected {
                rule: "block".into(),
                detail: "USBGuard refused it".into()
            })
        );
    }
}
