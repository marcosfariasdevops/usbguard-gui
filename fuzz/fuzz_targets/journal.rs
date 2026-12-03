#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|text: &str| {
    if let Ok(journal) = usbguard_gui_core::apply::Journal::parse(text) {
        assert_eq!(usbguard_gui_core::apply::Journal::parse(&journal.render()), Ok(journal));
    }
});
