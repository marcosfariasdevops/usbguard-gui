//! The Presets page and the pages of a preset's rules and text: their messages made from values
//! (`usbguard_gui_core::text::pages::presets::Page`), one typed call each.

#![expect(
    clippy::unnecessary_box_returns,
    reason = "cxx-qt makes a boxed constructor for every object, and this one has no state to make it bigger"
)]

use cxx_qt_lib::QString;
use usbguard_gui_core::text::pages::Page;
use usbguard_gui_core::text::pages::presets::Page as Presets;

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

        /// The active preset `preset` no longer matches the rules USBGuard has.
        #[qinvokable]
        fn active_modified(self: &PresetsText, preset: &QString) -> QString;

        /// The name a copy of `preset` is given first.
        #[qinvokable]
        fn copy_name(self: &PresetsText, preset: &QString) -> QString;

        /// The title of the Save review of `preset`.
        #[qinvokable]
        fn save_title(self: &PresetsText, preset: &QString) -> QString;

        /// The title of the file dialog that exports `preset`.
        #[qinvokable]
        fn export_title(self: &PresetsText, preset: &QString) -> QString;

        /// What deleting `preset` does.
        #[qinvokable]
        fn delete_text(self: &PresetsText, preset: &QString) -> QString;

        /// What discarding the unsaved changes of `preset` does.
        #[qinvokable]
        fn discard_text(self: &PresetsText, preset: &QString) -> QString;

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

    fn save_title(&self, preset: &QString) -> QString {
        presets(Presets::SaveTitle {
            preset: preset.to_string(),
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
