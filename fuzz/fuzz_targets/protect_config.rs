#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|text: &str| {
    let _ = usbguard_gui_core::protect::Configured::parse(text);
});
