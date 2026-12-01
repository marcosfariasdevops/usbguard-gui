//! Input devices `USBGuard` never sees, counted from `/sys/class/input` for the lock-out guard
//! ([`crate::guard`]).
//!
//! Built-in keyboards and touchpads (i8042, I2C and HID over I2C) and Bluetooth input are not USB,
//! so blocking every USB device does not stop them: they count as a working input device. USB
//! input is left out because the guard handles it from the daemon's device list, and virtual
//! devices (uinput, `ydotool`, remote-desktop injectors) because they are not hardware.
//!
//! A device is read from `inputN/id/bustype`, `inputN/capabilities/{ev,key}` and the path its
//! `device` link leads to. Which kind it is comes from what it can do, not from its name:
//! `Power Button`, `Video Bus`, `Lid Switch` and `PC Speaker` have keys, switches or sounds but no
//! letters and no pointer buttons.
//!
//! The Flatpak reads this tree with no extra permission (tried on the KDE 6.11 runtime), as it reads
//! `/sys/bus/usb/devices` ([ADR 0005](../../../../docs/adr/0005-flatpak-sandbox.md)).
//!
//! The guard takes one number, so [`count`] returns the devices that are a keyboard, a pointer or both,
//! each once.

use std::fs;
use std::path::Path;

#[cfg(test)]
mod tests;

/// Where the kernel lists input devices, under the sysfs root.
const CLASS: &str = "class/input";

const BUS_USB: u32 = 0x03;
const BUS_VIRTUAL: u32 = 0x06;

const EV_KEY: usize = 0x01;
const EV_REL: usize = 0x02;
const EV_ABS: usize = 0x03;

const KEY_Q: usize = 16;
const KEY_A: usize = 30;
const KEY_Z: usize = 44;
const BTN_LEFT: usize = 0x110;
const BTN_TOUCH: usize = 0x14a;

/// What an input device can be used as.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Kind {
    keyboard: bool,
    pointer: bool,
}

/// How many working keyboards and pointers outside `USBGuard`'s view `sysfs` (`/sys` on a real
/// system) lists. A directory that is missing or unreadable counts as none: the guard then errs
/// towards warning.
#[must_use]
pub fn count(sysfs: &Path) -> usize {
    let Ok(entries) = fs::read_dir(sysfs.join(CLASS)) else {
        return 0;
    };
    entries
        .filter_map(Result::ok)
        .filter(|entry| is_input_node(&entry.file_name().to_string_lossy()))
        .filter(|entry| {
            let kind = kind_of(&entry.path());
            kind.keyboard || kind.pointer
        })
        .count()
}

/// `input3`, not `event3` or `mouse0`: the event nodes hang off the `inputN` device.
fn is_input_node(name: &str) -> bool {
    name.strip_prefix("input")
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

fn kind_of(dir: &Path) -> Kind {
    let none = Kind::default();
    let Some(bus) =
        read(&dir.join("id/bustype")).and_then(|s| u32::from_str_radix(s.trim(), 16).ok())
    else {
        return none;
    };
    if bus == BUS_USB || bus == BUS_VIRTUAL || is_virtual(dir) {
        return none;
    }
    let ev = read(&dir.join("capabilities/ev")).unwrap_or_default();
    let key = read(&dir.join("capabilities/key")).unwrap_or_default();
    let has_ev = |bit| has_bit(&ev, bit);
    let has_key = |bit| has_bit(&key, bit);
    Kind {
        keyboard: has_ev(EV_KEY) && [KEY_Q, KEY_A, KEY_Z].into_iter().all(has_key),
        pointer: (has_ev(EV_REL) && has_key(BTN_LEFT))
            || (has_ev(EV_ABS) && (has_key(BTN_LEFT) || has_key(BTN_TOUCH))),
    }
}

/// Whether the device sits under `/sys/devices/virtual`, where uinput devices live whatever bus
/// id their creator wrote.
fn is_virtual(dir: &Path) -> bool {
    fs::canonicalize(dir).is_ok_and(|real| real.components().any(|c| c.as_os_str() == "virtual"))
}

fn read(path: &Path) -> Option<String> {
    fs::read_to_string(path).ok()
}

/// Bit `bit` of a kernel bitmap: hexadecimal words of `long` size separated by spaces, the highest
/// word first (`capabilities/key`: `ffffffff ffffffff ...`).
fn has_bit(bitmap: &str, bit: usize) -> bool {
    let words: Vec<&str> = bitmap.split_whitespace().collect();
    let width = usize::BITS as usize;
    let Some(index) = words.len().checked_sub(1 + bit / width) else {
        return false;
    };
    u64::from_str_radix(words[index], 16).is_ok_and(|word| word >> (bit % width) & 1 == 1)
}
