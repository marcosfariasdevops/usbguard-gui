//! What a device is, from its interface classes (the `with-interface` of its rule).

use crate::rule::InterfaceType;

/// A kind of device, in the order that decides which one a composite device is shown as: a
/// device that is a keyboard and a stick is shown as a keyboard, with the stick as an extra.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    Keyboard,
    Mouse,
    /// Any other HID device: a gamepad, a tablet, a button box.
    Input,
    Storage,
    Hub,
    Bluetooth,
    Audio,
    Camera,
    Printer,
    /// Network adapters and modems (communications and CDC data classes).
    Network,
    SmartCard,
    Other,
}

impl Kind {
    /// A stable name for the QML to switch on: no UI text.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Keyboard => "keyboard",
            Self::Mouse => "mouse",
            Self::Input => "input",
            Self::Storage => "storage",
            Self::Hub => "hub",
            Self::Bluetooth => "bluetooth",
            Self::Audio => "audio",
            Self::Camera => "camera",
            Self::Printer => "printer",
            Self::Network => "network",
            Self::SmartCard => "smartCard",
            Self::Other => "other",
        }
    }

    /// An icon of the icon theme for it.
    #[must_use]
    pub const fn icon(self) -> &'static str {
        match self {
            Self::Keyboard => "input-keyboard",
            Self::Mouse => "input-mouse",
            Self::Input => "input-gaming",
            Self::Storage | Self::Other => "drive-removable-media-usb",
            Self::Hub | Self::Network => "network-wired",
            Self::Bluetooth => "bluetooth",
            Self::Audio => "audio-card",
            Self::Camera => "camera-web",
            Self::Printer => "printer",
            Self::SmartCard => "smartcard",
        }
    }

    /// The kind one interface says.
    #[must_use]
    pub const fn of_interface(interface: InterfaceType) -> Self {
        let (class, subclass, protocol) = match interface {
            InterfaceType::Class(c) => (c, None, None),
            InterfaceType::Subclass(c, s) => (c, Some(s), None),
            InterfaceType::Protocol(c, s, p) => (c, Some(s), Some(p)),
        };
        match (class, subclass, protocol) {
            (0x03, _, Some(1)) => Self::Keyboard,
            (0x03, _, Some(2)) => Self::Mouse,
            (0x03, _, _) => Self::Input,
            (0x08, _, _) => Self::Storage,
            (0x09, _, _) => Self::Hub,
            (0xe0, Some(1), Some(1)) => Self::Bluetooth,
            (0x01, _, _) => Self::Audio,
            (0x0e, _, _) => Self::Camera,
            (0x07, _, _) => Self::Printer,
            (0x02 | 0x0a, _, _) => Self::Network,
            (0x0b, _, _) => Self::SmartCard,
            _ => Self::Other,
        }
    }

    /// The kinds of a device's interfaces, the one it is shown as first, each once. Never empty.
    #[must_use]
    pub fn of_interfaces(interfaces: &[InterfaceType]) -> Vec<Self> {
        let mut kinds: Vec<Self> = interfaces.iter().copied().map(Self::of_interface).collect();
        kinds.sort_unstable();
        kinds.dedup();
        if kinds.is_empty() {
            kinds.push(Self::Other);
        }
        kinds
    }
}

fn is_keyboard(device: &crate::daemon::Device) -> bool {
    let subject = crate::guard::Subject::from_rule(&device.rule);
    Kind::of_interfaces(subject.interfaces()).contains(&Kind::Keyboard)
}

/// Whether the device `handle` is a keyboard while another connected device is one too: a stick
/// that types arrives as a second keyboard.
#[must_use]
pub fn second_keyboard(
    devices: &[crate::daemon::Device],
    handle: crate::daemon::DeviceHandle,
) -> bool {
    devices.iter().any(|d| d.handle == handle && is_keyboard(d))
        && devices.iter().any(|d| d.handle != handle && is_keyboard(d))
}
