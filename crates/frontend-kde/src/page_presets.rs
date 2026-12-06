//! The Presets page and the pages of a preset's rules and text: their messages made from values
//! (`usbguard_gui_core::text::pages::presets::Page`), one typed call each.

#![expect(
    clippy::unnecessary_box_returns,
    reason = "cxx-qt makes a boxed constructor for every object, and this one has no state to make it bigger"
)]
// why: summary() takes every fact of a preset's row, which QML hands over one by one; the bridge declares it and
// cxx-qt generates its wrappers, which take no attribute of their own
#![expect(
    clippy::too_many_arguments,
    reason = "summary() takes every fact of a preset's row"
)]

use cxx_qt_lib::QString;
use usbguard_gui_core::text::pages::Page;
use usbguard_gui_core::text::pages::presets::{Page as Presets, PresetFacts, RuleFacts};

use usbguard_gui_core::text::{RowText, RulePage};

use crate::text::{count, row, say_page as say};

#[cxx_qt::bridge]
mod ffi {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        /// The Presets page and the pages of a preset's rules and text: their words made from values.
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        type PresetsText = super::PresetsTextRust;

        /// The heading over the `count` rules a change adds.
        #[qinvokable]
        fn rules_added(self: &PresetsText, n: i32) -> QString;

        /// The heading over the `count` rules a change removes.
        #[qinvokable]
        fn rules_removed(self: &PresetsText, n: i32) -> QString;

        /// The heading over the `count` rules a change moves.
        #[qinvokable]
        fn rules_moved(self: &PresetsText, n: i32) -> QString;

        /// What Apply does, and how many password prompts (`prompts`) it takes.
        #[qinvokable]
        fn apply_intro(self: &PresetsText, prompts: i32) -> QString;

        /// The active preset `preset` no longer matches the rules USBGuard has.
        #[qinvokable]
        fn active_modified(self: &PresetsText, preset: &QString) -> QString;

        /// The name a copy of `preset` is given first.
        #[qinvokable]
        fn copy_name(self: &PresetsText, preset: &QString) -> QString;

        /// The title of the Apply review of `preset`.
        #[qinvokable]
        fn apply_title(self: &PresetsText, preset: &QString) -> QString;

        /// The `count` devices Apply leaves blocked because their hub is not allowed: `names`, one per line.
        #[qinvokable]
        fn held_hub(self: &PresetsText, n: i32, names: &QString) -> QString;

        /// The `count` devices a condition decides, which Apply leaves as they are: `names`, one per line.
        #[qinvokable]
        fn held_condition(self: &PresetsText, n: i32, names: &QString) -> QString;

        /// The `count` devices a match or device rule decides, which Apply leaves as they are: `names`, one per line.
        #[qinvokable]
        fn held_unapplicable(self: &PresetsText, n: i32, names: &QString) -> QString;

        /// The title of the Save review of `preset`.
        #[qinvokable]
        fn save_title(self: &PresetsText, preset: &QString) -> QString;

        /// What Save all does with `count` presets.
        #[qinvokable]
        fn save_all_intro(self: &PresetsText, n: i32) -> QString;

        /// A saved preset in the Save all review: the rules it adds, removes and moves.
        #[qinvokable]
        fn save_all_saved(
            self: &PresetsText,
            preset: &QString,
            added: i32,
            removed: i32,
            moved: i32,
        ) -> QString;

        /// A preset never saved in the Save all review, with its `count` rules.
        #[qinvokable]
        fn save_all_new(self: &PresetsText, preset: &QString, n: i32) -> QString;

        /// The title of the file dialog that exports `preset`.
        #[qinvokable]
        fn export_title(self: &PresetsText, preset: &QString) -> QString;

        /// What deleting `preset` does.
        #[qinvokable]
        fn delete_text(self: &PresetsText, preset: &QString) -> QString;

        /// What discarding the unsaved changes of `preset` does.
        #[qinvokable]
        fn discard_text(self: &PresetsText, preset: &QString) -> QString;

        /// What a preset holds, in its row: `status` is the active preset's status when it is the active one ("active" or "modified"), else empty.
        #[qinvokable]
        fn summary(
            self: &PresetsText,
            status: &QString,
            unsaved: bool,
            saved: bool,
            not_reviewed: bool,
            rules: i32,
            broad: i32,
            disabled: i32,
            unreadable: i32,
        ) -> QString;

        /// The accessible name of the preset file at `path` that cannot be used.
        #[qinvokable]
        fn unusable_file(self: &PresetsText, path: &QString) -> QString;

        /// The accessible name of `preset`, with its `summary`.
        #[qinvokable]
        fn preset_accessible(self: &PresetsText, preset: &QString, summary: &QString) -> QString;

        /// The title of the page of the rules of `preset`.
        #[qinvokable]
        fn rules_of(self: &PresetsText, preset: &QString) -> QString;

        /// The title of the page of the rule text of `preset`.
        #[qinvokable]
        fn rule_text_of(self: &PresetsText, preset: &QString) -> QString;

        /// The active preset `preset` has changed and is not applied.
        #[qinvokable]
        fn changed_active(self: &PresetsText, preset: &QString) -> QString;

        /// `count` lines of the preset are not understood.
        #[qinvokable]
        fn unreadable(self: &PresetsText, n: i32) -> QString;

        /// What deleting the rule for `device` from the preset does.
        #[qinvokable]
        fn delete_rule_text(self: &PresetsText, device: &QString) -> QString;

        /// What a rule does: `target` and `reach` in words.
        #[qinvokable]
        fn decision(self: &PresetsText, target: &QString, reach: &QString) -> QString;

        /// What a rule says besides its decision.
        #[qinvokable]
        fn details(
            self: &PresetsText,
            disabled: bool,
            port: &QString,
            kinds: &QString,
            conditional: bool,
            comment: &QString,
        ) -> QString;

        /// The accessible name of the rule at `position` (from 1).
        #[qinvokable]
        fn rule_accessible(
            self: &PresetsText,
            position: i32,
            title: &QString,
            decision: &QString,
            disabled: bool,
        ) -> QString;

        /// A rule's place in the order, from 1.
        #[qinvokable]
        fn position(self: &PresetsText, position: i32) -> QString;

        /// How a sentence names a rule with this `label`, the name or the ID it names: the label, or the words for a rule
        /// that names no device.
        #[qinvokable]
        fn rule_name(self: &PresetsText, label: &QString) -> QString;

        /// The accessible name of the switch of the rule for `device`.
        #[qinvokable]
        fn rule_enabled(self: &PresetsText, device: &QString) -> QString;
    }
}

#[derive(Default)]
pub struct PresetsTextRust;

fn presets(page: Presets) -> QString {
    say(Page::Presets(page))
}

#[expect(
    clippy::unused_self,
    reason = "a Qt invokable has to take self; the words are core's and need no state"
)]
impl ffi::PresetsText {
    fn rules_added(&self, n: i32) -> QString {
        presets(Presets::RulesAdded { count: count(n) })
    }

    fn rules_removed(&self, n: i32) -> QString {
        presets(Presets::RulesRemoved { count: count(n) })
    }

    fn rules_moved(&self, n: i32) -> QString {
        presets(Presets::RulesMoved { count: count(n) })
    }

    fn apply_intro(&self, prompts: i32) -> QString {
        presets(Presets::ApplyIntro {
            prompts: count(prompts),
        })
    }

    fn active_modified(&self, preset: &QString) -> QString {
        presets(Presets::ActiveModified {
            preset: preset.to_string(),
        })
    }

    fn copy_name(&self, preset: &QString) -> QString {
        presets(Presets::CopyName {
            preset: preset.to_string(),
        })
    }

    fn apply_title(&self, preset: &QString) -> QString {
        presets(Presets::ApplyTitle {
            preset: preset.to_string(),
        })
    }

    fn held_hub(&self, n: i32, names: &QString) -> QString {
        presets(Presets::HeldHub {
            count: count(n),
            names: names.to_string(),
        })
    }

    fn held_condition(&self, n: i32, names: &QString) -> QString {
        presets(Presets::HeldCondition {
            count: count(n),
            names: names.to_string(),
        })
    }

    fn held_unapplicable(&self, n: i32, names: &QString) -> QString {
        presets(Presets::HeldUnapplicable {
            count: count(n),
            names: names.to_string(),
        })
    }

    fn save_title(&self, preset: &QString) -> QString {
        presets(Presets::SaveTitle {
            preset: preset.to_string(),
        })
    }

    fn save_all_intro(&self, n: i32) -> QString {
        presets(Presets::SaveAllIntro { count: count(n) })
    }

    fn save_all_saved(&self, preset: &QString, added: i32, removed: i32, moved: i32) -> QString {
        presets(Presets::SaveAllSaved {
            preset: preset.to_string(),
            added: count(added),
            removed: count(removed),
            moved: count(moved),
        })
    }

    fn save_all_new(&self, preset: &QString, n: i32) -> QString {
        presets(Presets::SaveAllNew {
            preset: preset.to_string(),
            count: count(n),
        })
    }

    fn export_title(&self, preset: &QString) -> QString {
        presets(Presets::ExportTitle {
            preset: preset.to_string(),
        })
    }

    fn delete_text(&self, preset: &QString) -> QString {
        presets(Presets::DeleteText {
            preset: preset.to_string(),
        })
    }

    fn discard_text(&self, preset: &QString) -> QString {
        presets(Presets::DiscardText {
            preset: preset.to_string(),
        })
    }

    fn summary(
        &self,
        status: &QString,
        unsaved: bool,
        saved: bool,
        not_reviewed: bool,
        rules: i32,
        broad: i32,
        disabled: i32,
        unreadable: i32,
    ) -> QString {
        presets(Presets::Summary(PresetFacts {
            active: !status.is_empty(),
            modified: status.to_string() == "modified",
            unsaved,
            saved,
            not_reviewed,
            rules: count(rules),
            broad: count(broad),
            disabled: count(disabled),
            unreadable: count(unreadable),
        }))
    }

    fn unusable_file(&self, path: &QString) -> QString {
        presets(Presets::UnusableFile {
            path: path.to_string(),
        })
    }

    fn preset_accessible(&self, preset: &QString, summary: &QString) -> QString {
        presets(Presets::PresetAccessible {
            preset: preset.to_string(),
            summary: summary.to_string(),
        })
    }

    fn rules_of(&self, preset: &QString) -> QString {
        presets(Presets::RulesOf {
            preset: preset.to_string(),
        })
    }

    fn rule_text_of(&self, preset: &QString) -> QString {
        presets(Presets::RuleTextOf {
            preset: preset.to_string(),
        })
    }

    fn changed_active(&self, preset: &QString) -> QString {
        presets(Presets::ChangedActive {
            preset: preset.to_string(),
        })
    }

    fn unreadable(&self, n: i32) -> QString {
        presets(Presets::Unreadable { count: count(n) })
    }

    fn delete_rule_text(&self, device: &QString) -> QString {
        presets(Presets::DeleteRuleText {
            device: device.to_string(),
        })
    }

    fn decision(&self, target: &QString, reach: &QString) -> QString {
        presets(Presets::Decision {
            target: target.to_string(),
            reach: reach.to_string(),
        })
    }

    fn details(
        &self,
        disabled: bool,
        port: &QString,
        kinds: &QString,
        conditional: bool,
        comment: &QString,
    ) -> QString {
        presets(Presets::Details(RuleFacts {
            disabled,
            port: port.to_string(),
            kinds: kinds.to_string(),
            conditional,
            comment: comment.to_string(),
        }))
    }

    fn rule_accessible(
        &self,
        position: i32,
        title: &QString,
        decision: &QString,
        disabled: bool,
    ) -> QString {
        presets(Presets::RuleAccessible {
            position: count(position),
            title: title.to_string(),
            decision: decision.to_string(),
            disabled,
        })
    }

    fn position(&self, position: i32) -> QString {
        presets(Presets::Position {
            position: count(position),
        })
    }

    fn rule_name(&self, label: &QString) -> QString {
        QString::from(
            row(&RowText::rule_in_sentence(
                &label.to_string(),
                RulePage::Preset,
            ))
            .as_str(),
        )
    }

    fn rule_enabled(&self, device: &QString) -> QString {
        presets(Presets::RuleEnabled {
            device: device.to_string(),
        })
    }
}
