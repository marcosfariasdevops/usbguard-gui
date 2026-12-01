//! Captured trees: the attributes the kernel writes for real devices, under a temporary sysfs root.

use super::{count, has_bit};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

struct Sysfs(PathBuf);

impl Sysfs {
    fn new() -> Self {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "usbguard-gui-inputs-{}-{}",
            std::process::id(),
            COUNT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(root.join("class/input")).unwrap();
        Self(root)
    }

    /// `class/input/<node>` linking to `devices/<parent>/<node>`, with the attributes the kernel gives it.
    fn device(&self, node: &str, parent: &str, bus: &str, ev: &str, key: &str) {
        let real = self.0.join("devices").join(parent).join(node);
        for file in [
            ("id", "bustype", bus),
            ("capabilities", "ev", ev),
            ("capabilities", "key", key),
        ] {
            std::fs::create_dir_all(real.join(file.0)).unwrap();
            std::fs::write(real.join(file.0).join(file.1), format!("{}\n", file.2)).unwrap();
        }
        std::os::unix::fs::symlink(&real, self.0.join("class/input").join(node)).unwrap();
    }

    fn count(&self) -> usize {
        count(&self.0)
    }
}

impl Drop for Sysfs {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A keyboard key map (Esc, Q, W, Enter, A, Z, Space, one more), as `capabilities/key` prints it.
fn keyboard_keys() -> String {
    bitmap(&[1, 16, 17, 28, 30, 44, 57, 100], 0)
}

/// The kernel's text for a set of bits: `long`-wide hex words, highest first.
fn bitmap(bits: &[usize], min_bits: usize) -> String {
    let width = usize::BITS as usize;
    let top = bits.iter().copied().max().unwrap_or(0).max(min_bits);
    let mut words = vec![0_u64; top / width + 1];
    for bit in bits {
        words[bit / width] |= 1 << (bit % width);
    }
    words
        .iter()
        .rev()
        .map(|w| format!("{w:x}"))
        .collect::<Vec<_>>()
        .join(" ")
}

const EV_KEY_ONLY: &str = "3"; // EV_SYN, EV_KEY
const EV_KEYBOARD: &str = "120013"; // + EV_MSC, EV_LED, EV_REP
const EV_RELATIVE: &str = "17"; // EV_SYN, EV_KEY, EV_REL
const EV_ABSOLUTE: &str = "b"; // EV_SYN, EV_KEY, EV_ABS

fn pointer_keys() -> String {
    bitmap(&[0x110, 0x111, 0x112], 0)
}

fn touchpad_keys() -> String {
    bitmap(&[0x110, 0x14a, 0x145, 0x14d], 0)
}

#[test]
fn a_built_in_keyboard_counts() {
    let sys = Sysfs::new();
    sys.device(
        "input3",
        "platform/i8042/serio0",
        "0011",
        EV_KEYBOARD,
        &keyboard_keys(),
    );
    assert_eq!(sys.count(), 1);
}

#[test]
fn an_i2c_touchpad_counts() {
    let sys = Sysfs::new();
    sys.device(
        "input7",
        "pci0000:00/0000:00:15.0/i2c_designware.0/i2c-0/i2c-DLL0945:00/0018:06CB:CE26.0001",
        "0018",
        EV_ABSOLUTE,
        &touchpad_keys(),
    );
    assert_eq!(sys.count(), 1);
}

#[test]
fn a_ps2_mouse_counts() {
    let sys = Sysfs::new();
    sys.device(
        "input4",
        "platform/i8042/serio1",
        "0011",
        EV_RELATIVE,
        &pointer_keys(),
    );
    assert_eq!(sys.count(), 1);
}

#[test]
fn a_bluetooth_keyboard_counts() {
    let sys = Sysfs::new();
    sys.device(
        "input21",
        "pci0000:00/usb1/1-7/1-7:1.0/bluetooth/hci0/hci0:256/0005:046D:B34E.0005",
        "0005",
        EV_KEYBOARD,
        &keyboard_keys(),
    );
    assert_eq!(sys.count(), 1);
}

#[test]
fn usb_input_does_not_count_the_guard_handles_it() {
    let sys = Sysfs::new();
    sys.device(
        "input9",
        "pci0000:00/usb1/1-2/1-2:1.0/0003:046D:C31C.0001",
        "0003",
        EV_KEYBOARD,
        &keyboard_keys(),
    );
    sys.device(
        "input10",
        "pci0000:00/usb1/1-3/1-3:1.0/0003:046D:C077.0002",
        "0003",
        EV_RELATIVE,
        &pointer_keys(),
    );
    assert_eq!(sys.count(), 0);
}

#[test]
fn buttons_switches_and_the_speaker_are_not_input_devices() {
    let sys = Sysfs::new();
    // power key only
    sys.device(
        "input0",
        "platform/LNXPWRBN:00",
        "0019",
        EV_KEY_ONLY,
        &bitmap(&[116], 0),
    );
    // brightness and display keys, no letters
    sys.device(
        "input1",
        "LNXSYSTM:00/LNXSYBUS:00/PNP0A08:00/LNXVIDEO:00",
        "0019",
        EV_KEY_ONLY,
        &bitmap(&[224, 225, 227], 0),
    );
    // EV_SYN, EV_SND
    sys.device("input2", "platform/pcspkr", "0010", "40001", "0");
    // EV_SYN, EV_SW
    sys.device("input5", "platform/PNP0C0D:00", "0019", "21", "0");
    assert_eq!(sys.count(), 0);
}

#[test]
fn virtual_devices_do_not_count_by_bus_or_by_place() {
    let sys = Sysfs::new();
    // a uinput keyboard that says it is virtual
    sys.device(
        "input30",
        "virtual/input",
        "0006",
        EV_KEYBOARD,
        &keyboard_keys(),
    );
    // a uinput pointer (ydotool) that claims an i8042-like bus but lives under /virtual
    sys.device(
        "input31",
        "virtual/input",
        "0011",
        EV_RELATIVE,
        &pointer_keys(),
    );
    assert_eq!(sys.count(), 0);
}

#[test]
fn a_laptop_counts_each_device_once() {
    let sys = Sysfs::new();
    sys.device(
        "input3",
        "platform/i8042/serio0",
        "0011",
        EV_KEYBOARD,
        &keyboard_keys(),
    );
    sys.device(
        "input7",
        "i2c/0018:06CB:CE26.0001",
        "0018",
        EV_ABSOLUTE,
        &touchpad_keys(),
    );
    sys.device(
        "input0",
        "platform/LNXPWRBN:00",
        "0019",
        EV_KEY_ONLY,
        &bitmap(&[116], 0),
    );
    sys.device(
        "input9",
        "usb1/1-2/0003:046D:C31C.0001",
        "0003",
        EV_KEYBOARD,
        &keyboard_keys(),
    );
    // the event node of input3 is not a second device
    std::fs::create_dir_all(sys.0.join("devices/platform/i8042/serio0/input3/event3")).unwrap();
    std::os::unix::fs::symlink(
        sys.0.join("devices/platform/i8042/serio0/input3/event3"),
        sys.0.join("class/input/event3"),
    )
    .unwrap();
    assert_eq!(sys.count(), 2);
}

#[test]
fn a_device_that_is_both_keyboard_and_pointer_counts_once() {
    let sys = Sysfs::new();
    let both = bitmap(&[1, 16, 30, 44, 0x110], 0);
    sys.device("input12", "bluetooth/0005:1.0001", "0005", "120017", &both);
    assert_eq!(sys.count(), 1);
}

#[test]
fn a_missing_or_empty_tree_counts_none() {
    assert_eq!(count(Path::new("/nonexistent/usbguard-gui-sysfs")), 0);
    assert_eq!(Sysfs::new().count(), 0);
}

#[test]
fn a_device_without_a_readable_bus_counts_none() {
    let sys = Sysfs::new();
    sys.device("input3", "platform/x", "zz", EV_KEYBOARD, &keyboard_keys());
    assert_eq!(sys.count(), 0);
}

#[test]
fn bitmaps_are_read_highest_word_first() {
    // bit 1 and bit 0x110 on 64-bit longs: word 4 holds 0x110 (bit 16 of it)
    let text = bitmap(&[1, 0x110], 0);
    assert!(has_bit(&text, 1));
    assert!(has_bit(&text, 0x110));
    assert!(!has_bit(&text, 0x111));
    assert!(!has_bit(&text, 5000));
    assert!(!has_bit("", 0));
    assert!(!has_bit("not hex", 0));
}
