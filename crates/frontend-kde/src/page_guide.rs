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

        /// The accessible name of a device to allow; `call_out` what is called out about it, or empty.
        #[qinvokable]
        fn device(
            self: &GuideText,
            name: &QString,
            kind: &QString,
            port: &QString,
            call_out: &QString,
        ) -> QString;

        /// A device's vendor and product and its USB ID.
        #[qinvokable]
        fn maker(self: &GuideText, maker: &QString, id: &QString) -> QString;

        /// A device's kind and port.
        #[qinvokable]
        fn kind_port(self: &GuideText, kind: &QString, port: &QString) -> QString;

        /// This version of USBGuard is not supported: `detail` is what is missing.
        #[qinvokable]
        fn incompatible(self: &GuideText, detail: &QString) -> QString;

        /// Put back the `rules` old rules, with `prompts` password prompts.
        #[qinvokable]
        fn restore(self: &GuideText, rules: i32, prompts: i32) -> QString;

        /// Finish the change that writes `rules` rules, with `prompts` password prompts.
        #[qinvokable]
        fn finish(self: &GuideText, rules: i32, prompts: i32) -> QString;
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

    fn device(
        &self,
        name: &QString,
        kind: &QString,
        port: &QString,
        call_out: &QString,
    ) -> QString {
        guide(Guide::Device {
            name: name.to_string(),
            kind: kind.to_string(),
            port: port.to_string(),
            call_out: call_out.to_string(),
        })
    }

    fn maker(&self, maker: &QString, id: &QString) -> QString {
        guide(Guide::Maker {
            maker: maker.to_string(),
            id: id.to_string(),
        })
    }

    fn kind_port(&self, kind: &QString, port: &QString) -> QString {
        guide(Guide::KindPort {
            kind: kind.to_string(),
            port: port.to_string(),
        })
    }

    fn incompatible(&self, detail: &QString) -> QString {
        guide(Guide::Incompatible {
            detail: detail.to_string(),
        })
    }

    fn restore(&self, rules: i32, prompts: i32) -> QString {
        guide(Guide::Restore {
            rules: count(rules),
            prompts: count(prompts),
        })
    }

    fn finish(&self, rules: i32, prompts: i32) -> QString {
        guide(Guide::Finish {
            rules: count(rules),
            prompts: count(prompts),
        })
    }
}
