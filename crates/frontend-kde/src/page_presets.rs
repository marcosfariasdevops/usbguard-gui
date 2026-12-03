//! The Presets page and the pages of a preset's rules and text: their messages made from values (`usbguard_gui_core::text::pages::presets::Page`), one typed call each.

#![expect(
    clippy::unnecessary_box_returns,
    reason = "cxx-qt makes a boxed constructor for every object, and this one has no state to make it bigger"
)]

#[cxx_qt::bridge]
mod ffi {
    extern "RustQt" {
        /// The Presets page and the pages of a preset's rules and text: their words made from values.
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        type PresetsText = super::PresetsTextRust;
    }
}

#[derive(Default)]
pub struct PresetsTextRust;
