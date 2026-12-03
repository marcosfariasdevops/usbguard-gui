//! Every message of the shared code: its context, its English and the values it is filled with. The words are the
//! glossary's (`docs/glossary.md`); `scripts/i18n/extract.sh` reads them from the calls of [`tr`] and [`trn`] here.

use super::{Entry, Value, tr};
use crate::devices::Kind;
use crate::ports::templates::Kind as PortKind;

/// What a frontend shows, by a typed id: a variant per message, its values as fields.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Message {
    /// What goes between two items of a list in running text.
    ListSeparator,
    /// A form label with the colon after it, which an adapter adds where its guidelines put one.
    LabelColon { label: String },
    /// The kind of a device, as the lists and the notifications name it.
    DeviceKind(Kind),
    /// A device's main kind and the other kinds it also is.
    DeviceKinds { kind: Kind, also: Vec<Kind> },
    /// A kind of device a port can be kept for, in the list a port template picks from.
    PortKind(PortKind),
}

impl Message {
    /// The message's words before translation, with its values.
    #[must_use]
    pub fn entry(&self) -> Entry {
        match self {
            Self::ListSeparator => tr(
                "@info what separates the items of a list in running text",
                ", ",
            ),
            Self::LabelColon { label } => tr(
                "@label:textbox {label} is the label of a field, followed by its colon",
                "{label}:",
            )
            .with("label", label.as_str()),
            Self::DeviceKind(kind) => kind_name(*kind),
            Self::DeviceKinds { kind, also } if also.is_empty() => kind_name(*kind),
            Self::DeviceKinds { kind, also } => tr(
                "@info {kind} is the kind of device, {also} a list of more kinds",
                "{kind}, also {also}",
            )
            .with("kind", Self::DeviceKind(*kind))
            .with(
                "also",
                Value::List(also.iter().copied().map(Self::DeviceKind).collect()),
            ),
            Self::PortKind(kind) => port_kind_name(*kind),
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
    .chain(PortKind::ALL.into_iter().map(Message::PortKind))
    .chain([
        Message::ListSeparator,
        Message::LabelColon {
            label: "Name".into(),
        },
        Message::DeviceKinds {
            kind: Kind::Keyboard,
            also: vec![Kind::Storage, Kind::Audio],
        },
    ])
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

fn port_kind_name(kind: PortKind) -> Entry {
    match kind {
        PortKind::Input => tr(
            "@item:inlistbox kind of USB device",
            "Keyboards, mice and other input devices",
        ),
        PortKind::Storage => tr("@item:inlistbox kind of USB device", "Storage"),
        PortKind::Audio => tr("@item:inlistbox kind of USB device", "Audio"),
        PortKind::Camera => tr("@item:inlistbox kind of USB device", "Cameras"),
        PortKind::Printer => tr("@item:inlistbox kind of USB device", "Printers"),
        PortKind::Network => tr(
            "@item:inlistbox kind of USB device",
            "Network adapters and modems",
        ),
        PortKind::SmartCard => tr("@item:inlistbox kind of USB device", "Smart card readers"),
        PortKind::Hub => tr("@item:inlistbox kind of USB device", "Hubs and docks"),
        PortKind::Bluetooth => tr("@item:inlistbox kind of USB device", "Bluetooth adapters"),
    }
}
