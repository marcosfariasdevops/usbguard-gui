//! The first-run and setup pages: their messages made from values (`usbguard_gui_core::text::pages::guide::Page`), one typed call each.

#![expect(
    clippy::unnecessary_box_returns,
    reason = "cxx-qt makes a boxed constructor for every object, and this one has no state to make it bigger"
)]

#[cxx_qt::bridge]
mod ffi {
    extern "RustQt" {
        /// The first-run and setup pages: their words made from values.
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        type GuideText = super::GuideTextRust;
    }
}

#[derive(Default)]
pub struct GuideTextRust;
