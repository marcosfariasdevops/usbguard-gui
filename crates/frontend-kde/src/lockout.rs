//! The lock-out warnings (ADR 0026): what blocking, deleting or changing something would leave without a keyboard or
//! mouse. The words are `usbguard_gui_core::text`'s; this singleton makes each message from what the page knows (whether
//! the lock-out is certain, the device's name, the names of the devices that would stop working, one per line) and hands
//! the QML the finished text.

#![expect(
    clippy::unnecessary_box_returns,
    reason = "cxx-qt makes a boxed constructor for every object, and this one has no state to make it bigger"
)]

use cxx_qt_lib::QString;
use usbguard_gui_core::guard::Certainty;
use usbguard_gui_core::text::Message;

use crate::keys;
use crate::text as words;

#[cxx_qt::bridge]
mod ffi {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        /// The lock-out warnings, finished. `certain`: no keyboard or mouse is known to keep working, rather than
        /// possibly none; `device` the device's name; `names` the devices that would stop working, one per line.
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        type LockoutText = super::LockoutTextRust;

        /// The title of the question before blocking a device.
        #[qinvokable]
        fn block_title(self: &LockoutText, certain: bool) -> QString;

        /// The question before blocking a device.
        #[qinvokable]
        fn block_text(
            self: &LockoutText,
            certain: bool,
            device: &QString,
            names: &QString,
        ) -> QString;

        /// The title of the question before deleting a device's rule from USBGuard.
        #[qinvokable]
        fn delete_title(self: &LockoutText, certain: bool) -> QString;

        /// The question before deleting a device's rule from USBGuard.
        #[qinvokable]
        fn delete_text(
            self: &LockoutText,
            certain: bool,
            device: &QString,
            names: &QString,
        ) -> QString;

        /// The title of the question before a change to a rule of a preset: `action` is the rule editor's (`delete`,
        /// `enabled`, `target`, `moveUp`, `moveDown`), `enabling` whether an `enabled` turns the rule on.
        #[qinvokable]
        fn change_title(self: &LockoutText, action: &QString, enabling: bool) -> QString;

        /// The question before a change to the rule of a device in a preset.
        #[qinvokable]
        fn change_text(self: &LockoutText, device: &QString, names: &QString) -> QString;

        /// The title of the question before saving the text of a preset.
        #[qinvokable]
        fn preset_text_title(self: &LockoutText) -> QString;

        /// The question before saving the text of a preset.
        #[qinvokable]
        fn preset_text_text(self: &LockoutText, names: &QString) -> QString;

        /// The title of the question before writing a port template.
        #[qinvokable]
        fn template_title(self: &LockoutText) -> QString;

        /// The question before writing a port template.
        #[qinvokable]
        fn template_text(self: &LockoutText, names: &QString) -> QString;

        /// The title of the question before settling an interrupted change, by restoring the old rules or finishing it.
        #[qinvokable]
        fn settle_title(self: &LockoutText, restore: bool) -> QString;

        /// The question before settling an interrupted change.
        #[qinvokable]
        fn settle_text(self: &LockoutText, names: &QString) -> QString;

        /// The short warning that no keyboard or mouse would work after the next restart.
        #[qinvokable]
        fn next_restart(self: &LockoutText) -> QString;

        /// The warning in the review before applying a preset.
        #[qinvokable]
        fn apply_text(self: &LockoutText, names: &QString) -> QString;

        /// The warning in the review of the rules the first run writes.
        #[qinvokable]
        fn generate_text(self: &LockoutText, names: &QString) -> QString;
    }
}

#[derive(Default)]
pub struct LockoutTextRust;

fn say(message: &Message) -> QString {
    QString::from(words::show(message).as_str())
}

fn names_of(lines: &QString) -> Vec<String> {
    Message::lockout_names(&lines.to_string())
}

fn certainty(certain: bool) -> Certainty {
    Message::lockout_certainty(certain)
}

#[expect(
    clippy::unused_self,
    reason = "a Qt invokable has to take self; the words are core's and need no state"
)]
impl ffi::LockoutText {
    fn block_title(&self, certain: bool) -> QString {
        say(&Message::LockoutBlockTitle(certainty(certain)))
    }

    fn block_text(&self, certain: bool, device: &QString, names: &QString) -> QString {
        say(&Message::LockoutBlock {
            certainty: certainty(certain),
            device: device.to_string(),
            names: names_of(names),
        })
    }

    fn delete_title(&self, certain: bool) -> QString {
        say(&Message::LockoutDeleteTitle(certainty(certain)))
    }

    fn delete_text(&self, certain: bool, device: &QString, names: &QString) -> QString {
        say(&Message::LockoutDelete {
            certainty: certainty(certain),
            device: device.to_string(),
            names: names_of(names),
        })
    }

    fn change_title(&self, action: &QString, enabling: bool) -> QString {
        say(&Message::lockout_change_title(
            keys::pending_action(&action.to_string()),
            enabling,
        ))
    }

    fn change_text(&self, device: &QString, names: &QString) -> QString {
        say(&Message::LockoutChange {
            device: device.to_string(),
            names: names_of(names),
        })
    }

    fn preset_text_title(&self) -> QString {
        say(&Message::LockoutPresetTextTitle)
    }

    fn preset_text_text(&self, names: &QString) -> QString {
        say(&Message::LockoutPresetText {
            names: names_of(names),
        })
    }

    fn template_title(&self) -> QString {
        say(&Message::LockoutTemplateTitle)
    }

    fn template_text(&self, names: &QString) -> QString {
        say(&Message::LockoutTemplate {
            names: names_of(names),
        })
    }

    fn settle_title(&self, restore: bool) -> QString {
        say(&Message::LockoutSettleTitle { restore })
    }

    fn settle_text(&self, names: &QString) -> QString {
        say(&Message::LockoutSettle {
            names: names_of(names),
        })
    }

    fn next_restart(&self) -> QString {
        say(&Message::LockoutNextRestart)
    }

    fn apply_text(&self, names: &QString) -> QString {
        say(&Message::LockoutApply {
            names: names_of(names),
        })
    }

    fn generate_text(&self, names: &QString) -> QString {
        say(&Message::LockoutGenerate {
            names: names_of(names),
        })
    }
}
