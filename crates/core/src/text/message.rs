//! Every message of the shared code: its context, its English and the values it is filled with. The words are the
//! glossary's (`docs/glossary.md`); `scripts/i18n/extract.sh` reads them from the calls of [`tr`] and [`trn`] here.

use super::{Entry, tr};
use crate::devices::Kind;

/// What a frontend shows, by a typed id: a variant per message, its values as fields.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Message {
    /// The kind of a device, as the lists and the notifications name it.
    DeviceKind(Kind),
}

impl Message {
    /// The message's words before translation, with its values.
    #[must_use]
    pub fn entry(&self) -> Entry {
        match self {
            Self::DeviceKind(kind) => kind_name(*kind),
        }
    }
}

/// One message of each variant, with values, for the tests that hold every message to the rules.
#[cfg(test)]
pub fn samples() -> Vec<Message> {
    [
        Kind::Keyboard,
        Kind::Mouse,
        Kind::Input,
        Kind::Storage,
        Kind::Hub,
        Kind::Bluetooth,
        Kind::Audio,
        Kind::Camera,
        Kind::Printer,
        Kind::Network,
        Kind::SmartCard,
        Kind::Other,
    ]
    .into_iter()
    .map(Message::DeviceKind)
    .collect()
}

fn kind_name(kind: Kind) -> Entry {
    match kind {
        Kind::Keyboard => tr("@label kind of USB device", "Keyboard"),
        Kind::Mouse => tr("@label kind of USB device", "Mouse"),
        Kind::Input => tr("@label kind of USB device", "Input device"),
        Kind::Storage => tr("@label kind of USB device", "Storage"),
        Kind::Hub => tr("@label kind of USB device", "Hub"),
        Kind::Bluetooth => tr("@label kind of USB device", "Bluetooth adapter"),
        Kind::Audio => tr("@label kind of USB device", "Audio"),
        Kind::Camera => tr("@label kind of USB device", "Camera"),
        Kind::Printer => tr("@label kind of USB device", "Printer"),
        Kind::Network => tr("@label kind of USB device", "Network or modem"),
        Kind::SmartCard => tr("@label kind of USB device", "Smart card reader"),
        Kind::Other => tr("@label kind of USB device", "Other device"),
    }
}
