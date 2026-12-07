//! The words of a port and of what the Presets page offers, chosen from the values: which sentence a port's
//! contents, title or template calls for, what a device or a layout without a name is called, and the reason
//! beside a disabled Apply. A frontend shows what these give; it chooses nothing.
//!
//! The sentences are messages of the Ports and Presets groups, so nothing new reaches the catalog. A message
//! that holds another's words (a device's name in a port's contents) has them finished in the text of the
//! process first, as [`crate::text::show`] does.

use super::Message;
use crate::ports::templates::{Applied, Kind, Shape};
use crate::ports::{Contents, Entry, Title};
use crate::presets::{ApplyHint, ListRow};
use crate::text::pages::{self, Page, ports_settings, presets as presets_text};
use crate::text::{Text, current};

const fn fixed(fixed: ports_settings::Fixed) -> Message {
    Message::Fixed(pages::Fixed::PortsSettings(fixed))
}

fn page(page: ports_settings::Page) -> Message {
    Message::Page(Page::PortsSettings(page))
}

/// A device's name, or the word for one that has none, in `text`.
#[must_use]
pub fn device_name_in(text: &Text, label: &str) -> String {
    if label.is_empty() {
        text.show(&page(ports_settings::Page::UnnamedDevice)).text
    } else {
        label.to_owned()
    }
}

/// A layout's name, or the word for one the user did not name, in `text`.
#[must_use]
pub fn layout_name_in(text: &Text, name: &str) -> String {
    if name.is_empty() {
        text.show(&page(ports_settings::Page::UnnamedLayout)).text
    } else {
        name.to_owned()
    }
}

/// What is in a port, in a few words: the first device, and how many more.
#[must_use]
pub fn port_contents_in(text: &Text, entry: &Entry) -> String {
    match entry.contents() {
        Contents::Empty => text.show(&page(ports_settings::Page::Empty)).text,
        Contents::One(label) => device_name_in(text, label),
        Contents::More { first, others } => {
            text.show(&page(ports_settings::Page::Contents {
                first: device_name_in(text, first),
                count: u64::try_from(others).unwrap_or(u64::MAX),
            }))
            .text
        }
    }
}

/// How a port is called: the user's name, else the kernel's names.
#[must_use]
pub fn port_title_in(text: &Text, entry: &Entry) -> String {
    match entry.title() {
        Title::Named(name) => name.to_owned(),
        Title::Kernel(names) => {
            text.show(&page(ports_settings::Page::PortNamed { names }))
                .text
        }
    }
}

/// What the button of a port in the outline says: the user's name and what is in it, or only what is in it.
#[must_use]
pub fn port_button_in(text: &Text, entry: &Entry) -> String {
    let contents = port_contents_in(text, entry);
    match entry.title() {
        Title::Named(name) => {
            text.show(&page(ports_settings::Page::PortButton {
                name: name.to_owned(),
                contents,
            }))
            .text
        }
        Title::Kernel(_) => contents,
    }
}

/// A device's name, or the word for one that has none.
#[must_use]
pub fn device_name(label: &str) -> String {
    device_name_in(current(), label)
}

/// A layout's name, or the word for one the user did not name.
#[must_use]
pub fn layout_name(name: &str) -> String {
    layout_name_in(current(), name)
}

/// What is in a port, in a few words.
#[must_use]
pub fn port_contents(entry: &Entry) -> String {
    port_contents_in(current(), entry)
}

/// How a port is called.
#[must_use]
pub fn port_title(entry: &Entry) -> String {
    port_title_in(current(), entry)
}

/// What the button of a port in the outline says.
#[must_use]
pub fn port_button(entry: &Entry) -> String {
    port_button_in(current(), entry)
}

impl Message {
    /// What a screen reader says of a port: its title, what is in it and its state.
    #[must_use]
    pub fn port_accessible(entry: &Entry) -> Self {
        Self::port_accessible_in(current(), entry)
    }

    /// [`Message::port_accessible`] with the words in `text`.
    #[must_use]
    pub fn port_accessible_in(text: &Text, entry: &Entry) -> Self {
        page(ports_settings::Page::PortAccessible {
            name: port_title_in(text, entry),
            contents: port_contents_in(text, entry),
            state: text.show(&Self::PortStatus(entry.status)).text,
        })
    }

    /// A port's tooltip: its title and its state.
    #[must_use]
    pub fn port_tooltip(entry: &Entry) -> Self {
        Self::port_tooltip_in(current(), entry)
    }

    /// [`Message::port_tooltip`] with the words in `text`.
    #[must_use]
    pub fn port_tooltip_in(text: &Text, entry: &Entry) -> Self {
        page(ports_settings::Page::PortTooltip {
            name: port_title_in(text, entry),
            state: text.show(&Self::PortStatus(entry.status)).text,
        })
    }

    /// A device in a port, for a screen reader: its name and its state (`state` is the state's own words).
    #[must_use]
    pub fn port_device_accessible(label: &str, state: &str) -> Self {
        page(ports_settings::Page::DeviceAccessible {
            name: device_name(label),
            state: state.to_owned(),
        })
    }

    /// A USB controller in the tree, by where it is in the computer.
    #[must_use]
    pub fn port_controller(place: &str) -> Self {
        page(ports_settings::Page::Controller {
            place: place.to_owned(),
        })
    }

    /// What to warn of before a port is kept to `kind`; `None` for a kind with nothing to warn of. Input is
    /// the kind a stick that types belongs to, so keeping a port to it lets such a stick in.
    #[must_use]
    pub const fn kind_warning(kind: Kind) -> Option<Self> {
        match kind {
            Kind::Input => Some(fixed(ports_settings::Fixed::KeyboardWarning)),
            Kind::Storage
            | Kind::Audio
            | Kind::Camera
            | Kind::Printer
            | Kind::Network
            | Kind::SmartCard
            | Kind::Hub
            | Kind::Bluetooth => None,
        }
    }

    /// What a port's template does, in a sentence.
    #[must_use]
    pub fn template_sentence(applied: &Applied) -> Self {
        Self::template_sentence_in(current(), applied)
    }

    /// [`Message::template_sentence`] with the words in `text`.
    #[must_use]
    pub fn template_sentence_in(text: &Text, applied: &Applied) -> Self {
        match applied.template {
            Shape::Block => fixed(ports_settings::Fixed::TemplateBlock),
            Shape::Devices => page(ports_settings::Page::TemplateDevices {
                count: u64::try_from(applied.devices).unwrap_or(u64::MAX),
            }),
            Shape::Kind => page(ports_settings::Page::TemplateKind {
                kind: applied
                    .kind
                    .map_or_else(String::new, |kind| text.show(&Self::PortKind(kind)).text),
            }),
            Shape::Custom => fixed(ports_settings::Fixed::TemplateChanged),
        }
    }

    /// Why Apply is off or comes with a catch.
    #[must_use]
    pub const fn apply_hint(hint: ApplyHint) -> Self {
        let fixed = match hint {
            ApplyHint::EndPausedFirst => presets_text::Fixed::EndPausedFirst,
            ApplyHint::NotUnderstood => presets_text::Fixed::NotUnderstood,
            ApplyHint::StoreNotRead => presets_text::Fixed::StoreNotRead,
            ApplyHint::SaveFirst => presets_text::Fixed::SaveFirst,
            ApplyHint::AppliesSaved => presets_text::Fixed::AppliesSaved,
        };
        Self::Fixed(pages::Fixed::Presets(fixed))
    }

    /// What Export of a row of the presets does, or why it is off.
    #[must_use]
    pub const fn export_hint(row: &ListRow) -> Self {
        Self::Fixed(pages::Fixed::Presets(if row.can_export {
            presets_text::Fixed::ExportHint
        } else {
            presets_text::Fixed::NotUnderstood
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::Correction;
    use crate::ports::templates::Kind as PortKind;
    use crate::ports::{ConnectType, Half, Plugged, Port, PortId, Status};

    fn entry() -> Entry {
        Entry {
            port: Port {
                id: PortId::from_string("pci#1".to_owned()),
                controller: "pci".to_owned(),
                connect_type: ConnectType::Hotplug,
                location: None,
                halves: ["1-1", "2-1"]
                    .map(|via| Half {
                        via_port: via.to_owned(),
                        super_speed: false,
                        device: None,
                    })
                    .to_vec(),
                parent: None,
                behind_removable_hub: false,
            },
            status: Status::Empty,
            devices: Vec::new(),
            correction: Correction::default(),
            firmware_side: None,
        }
    }

    fn plugged(label: &str) -> Plugged {
        Plugged {
            handle: None,
            label: label.to_owned(),
            state: Some(crate::daemon::DeviceTarget::Allow),
        }
    }

    fn english() -> Text {
        Text::english()
    }

    fn said(message: &Message) -> String {
        english().show(message).text
    }

    #[test]
    fn what_is_in_a_port_is_empty_one_or_one_and_more() {
        let mut entry = entry();
        assert_eq!(port_contents_in(&english(), &entry), "Empty");
        entry.devices = vec![plugged("Mouse")];
        assert_eq!(port_contents_in(&english(), &entry), "Mouse");
        entry.devices = vec![plugged(""), plugged("Hub")];
        assert_eq!(
            port_contents_in(&english(), &entry),
            "Unnamed device and 1 more"
        );
        entry.devices = vec![plugged("Mouse"), plugged("Hub"), plugged("Key")];
        assert_eq!(port_contents_in(&english(), &entry), "Mouse and 2 more");
    }

    #[test]
    fn a_port_is_called_by_the_user_or_by_the_kernel() {
        let mut entry = entry();
        assert_eq!(port_title_in(&english(), &entry), "Port 1-1, 2-1");
        assert_eq!(port_button_in(&english(), &entry), "Empty");
        entry.correction.name = "Left".to_owned();
        entry.devices = vec![plugged("Mouse")];
        assert_eq!(port_title_in(&english(), &entry), "Left");
        assert_eq!(port_button_in(&english(), &entry), "Left: Mouse");
    }

    #[test]
    fn what_a_screen_reader_and_a_tooltip_say_of_a_port() {
        let entry = entry();
        let accessible = said(&Message::port_accessible_in(&english(), &entry));
        assert!(accessible.contains("Port 1-1, 2-1"), "{accessible}");
        assert!(accessible.contains("Empty"), "{accessible}");
        let tooltip = said(&Message::port_tooltip_in(&english(), &entry));
        assert!(tooltip.starts_with("Port 1-1, 2-1 · "), "{tooltip}");
    }

    #[test]
    fn only_the_kind_a_stick_that_types_belongs_to_has_a_warning() {
        for kind in PortKind::ALL {
            let warning = Message::kind_warning(kind);
            assert_eq!(warning.is_some(), kind == PortKind::Input, "{kind:?}");
        }
        let warning = Message::kind_warning(PortKind::Input).expect("a warning");
        assert!(said(&warning).contains("BadUSB"));
    }

    #[test]
    fn a_port_holds_the_devices_in_either_of_its_halves() {
        let entry = entry();
        assert!(entry.holds("1-1"));
        assert!(entry.holds("2-1"));
        assert!(!entry.holds("1-10"), "a longer name is another port");
        assert!(!entry.holds(""));
    }

    #[test]
    fn something_without_a_name_has_the_word_for_none() {
        assert_eq!(device_name_in(&english(), ""), "Unnamed device");
        assert_eq!(device_name_in(&english(), "Mouse"), "Mouse");
        assert_eq!(layout_name_in(&english(), ""), "Unnamed layout");
        assert_eq!(layout_name_in(&english(), "Dock"), "Dock");
    }

    #[test]
    fn a_template_is_told_by_its_kind_even_when_the_kind_is_gone() {
        let applied = |template, kind, devices| Applied {
            template,
            kind,
            devices,
            stale: false,
        };
        let sentence =
            |applied: &Applied| said(&Message::template_sentence_in(&english(), applied));
        assert_eq!(
            sentence(&applied(Shape::Block, None, 0)),
            "Blocks every device in this port."
        );
        assert!(sentence(&applied(Shape::Devices, None, 2)).contains("2 listed devices"));
        assert!(sentence(&applied(Shape::Kind, Some(PortKind::Storage), 0)).contains("one kind"));
        // the old page said the kind's sentence for any kind, with no name
        assert!(sentence(&applied(Shape::Kind, None, 0)).contains("one kind"));
        assert_eq!(
            sentence(&applied(Shape::Custom, None, 0)),
            "This port's template rules were changed by hand."
        );
    }

    #[test]
    fn every_apply_hint_has_its_words() {
        for hint in [
            ApplyHint::EndPausedFirst,
            ApplyHint::NotUnderstood,
            ApplyHint::StoreNotRead,
            ApplyHint::SaveFirst,
            ApplyHint::AppliesSaved,
        ] {
            assert_ne!(said(&Message::apply_hint(hint)), "", "{hint:?}");
        }
    }
}
