#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|text: &str| {
    if let Ok(rule) = usbguard_gui_core::rule::parse_rule(text) {
        // what prints reads back (a panic here is a finding, like one in the parser)
        assert_eq!(usbguard_gui_core::rule::parse_rule(&rule.to_string()), Ok(rule));
    }
});
