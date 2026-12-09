//! The first-run and setup pages: their messages made from values (`usbguard_gui_core::text::pages::guide::Page`), one typed call each.

#![expect(
    clippy::unnecessary_box_returns,
    reason = "cxx-qt makes a boxed constructor for every object, and this one has no state to make it bigger"
)]

use cxx_qt_lib::QString;
use usbguard_gui_core::text::pages::{Page, guide::Page as Guide};

use crate::text::{count, say_page as say};

#[cxx_qt::bridge]
mod ffi {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        /// The first-run and setup pages: their words made from values.
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        type GuideText = super::GuideTextRust;

        /// Asks to confirm writing the first policy: `rules` rules, with `prompts` password prompts.
        #[qinvokable]
        fn write_confirm(self: &GuideText, rules: i32, prompts: i32) -> QString;

        /// Under the rules to write: `rules` rules, with `prompts` password prompts.
        #[qinvokable]
        fn rules_to_write(self: &GuideText, rules: i32, prompts: i32) -> QString;

    }
}

#[derive(Default)]
pub struct GuideTextRust;

fn guide(page: Guide) -> QString {
    say(Page::Guide(page))
}

#[expect(
    clippy::unused_self,
    reason = "a Qt invokable has to take self; the words are core's and need no state"
)]
impl ffi::GuideText {
    fn write_confirm(&self, rules: i32, prompts: i32) -> QString {
        guide(Guide::WriteConfirm {
            rules: count(rules),
            prompts: count(prompts),
        })
    }

    fn rules_to_write(&self, rules: i32, prompts: i32) -> QString {
        guide(Guide::RulesToWrite {
            rules: count(rules),
            prompts: count(prompts),
        })
    }
}
