#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|text: &str| {
    let _ = usbguard_gui_core::store::parse::<usbguard_gui_core::store::Settings>(text);
    let _ = usbguard_gui_core::store::parse::<usbguard_gui_core::store::State>(text);
});
