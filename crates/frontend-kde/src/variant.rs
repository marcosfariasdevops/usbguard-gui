//! The one place core's plain values become what the QML reads: a `QVariant` that holds a map (a JS object
//! there) or a list (a JS array), with the names the pages use. Core and the session hand out Rust types and no
//! JSON (#278); a frontend converts them for its toolkit, and this is the KDE frontend's conversion.
//!
//! The words in the values (a port's status, a side's name) are the catalog's, shown by [`crate::text`].

use cxx_qt_lib::{QList, QMap, QMapPair_QString_QVariant, QString, QVariant};
use usbguard_gui_core::activity;
use usbguard_gui_core::desktop::DeviceSummary;
use usbguard_gui_core::ports::templates::{Applied, Kind};
use usbguard_gui_core::ports::{
    Contents, Entry, Layouts, Line, Outline, Plugged, Side, Title, state_icon,
};
use usbguard_gui_core::rule::BroadRule;
use usbguard_gui_core::text::Message;
use usbguard_gui_core::text::pages::{self, Page, ports_settings};

use crate::text as words;

/// A value the QML reads as a JS object or array.
pub trait ToVariant {
    fn to_variant(&self) -> QVariant;
}

/// A string.
pub fn text(value: &str) -> QVariant {
    QVariant::from(&QString::from(value))
}

/// A boolean.
pub fn flag(value: bool) -> QVariant {
    QVariant::from(&value)
}

/// A whole number, as large as a QML `int` holds.
pub fn int(value: usize) -> QVariant {
    QVariant::from(&i32::try_from(value).unwrap_or(i32::MAX))
}

/// A JS object with these properties.
pub fn map<const N: usize>(pairs: [(&str, QVariant); N]) -> QVariant {
    let map: QMap<QMapPair_QString_QVariant> = pairs
        .into_iter()
        .map(|(key, value)| (QString::from(key), value))
        .collect();
    QVariant::from(&map)
}

/// A JS array of these values.
pub fn list(items: impl IntoIterator<Item = QVariant>) -> QVariant {
    let list: QList<QVariant> = items.into_iter().collect();
    QVariant::from(&list)
}

/// A JS array of what each of `items` converts to.
pub fn list_of<'a, T: ToVariant + 'a>(items: impl IntoIterator<Item = &'a T>) -> QVariant {
    list(items.into_iter().map(ToVariant::to_variant))
}

/// The text of a catalog message, in KDE's form.
fn say(message: &Message) -> QVariant {
    text(&words::show(message))
}

/// A message of the Ports page, in KDE's form.
fn ports_page(page: ports_settings::Page) -> String {
    words::show(&Message::Page(Page::PortsSettings(page)))
}

/// A message of the Ports page that has no values, in KDE's form.
fn ports_fixed(fixed: ports_settings::Fixed) -> String {
    words::show(&Message::Fixed(pages::Fixed::PortsSettings(fixed)))
}

/// A device's name, or the word for one that has none.
fn device_name(label: &str) -> String {
    if label.is_empty() {
        ports_fixed(ports_settings::Fixed::UnnamedDevice)
    } else {
        label.to_owned()
    }
}

/// What is in a port, in a few words.
fn contents_text(entry: &Entry) -> String {
    match entry.contents() {
        Contents::Empty => ports_fixed(ports_settings::Fixed::Empty),
        Contents::One(label) => device_name(label),
        Contents::More { first, others } => ports_page(ports_settings::Page::Contents {
            first: device_name(first),
            count: others as u64,
        }),
    }
}

/// How a port is called: the user's name, else the kernel's.
fn title_text(entry: &Entry) -> String {
    match entry.title() {
        Title::Named(name) => name.to_owned(),
        Title::Kernel(names) => ports_page(ports_settings::Page::PortNamed { names }),
    }
}

/// What a button of a port in the outline says.
fn button_text(entry: &Entry) -> String {
    match entry.title() {
        Title::Named(name) => ports_page(ports_settings::Page::PortButton {
            name: name.to_owned(),
            contents: contents_text(entry),
        }),
        Title::Kernel(_) => contents_text(entry),
    }
}

/// What a screen reader says of a port.
fn accessible_text(entry: &Entry) -> String {
    ports_page(ports_settings::Page::PortAccessible {
        name: title_text(entry),
        contents: contents_text(entry),
        state: words::show(&Message::PortStatus(entry.status)),
    })
}

impl ToVariant for Plugged {
    /// `{handle, label, name, state, stateText, icon, accessibleName}`; `handle` is -1 when the daemon does not list it
    /// and `name` is the label, or the word for none.
    fn to_variant(&self) -> QVariant {
        let state_text = words::show(&Message::device_state_key(self.state));
        map([
            ("handle", QVariant::from(&self.handle.map_or(-1, i64::from))),
            ("label", text(&self.label)),
            ("name", text(&device_name(&self.label))),
            ("state", text(self.state)),
            ("stateText", text(&state_text)),
            ("icon", text(state_icon(self.state))),
            (
                "accessibleName",
                text(&ports_page(ports_settings::Page::DeviceAccessible {
                    name: device_name(&self.label),
                    state: state_text,
                })),
            ),
        ])
    }
}

impl ToVariant for Entry {
    /// `{id, viaPorts, viaNames, usb3, external, dock, lid, status, statusText, icon, name, title, contents,
    /// buttonText, accessibleName, tooltip, hidden, side, firmwareSide, firmwareSideText, drawnSide, corrected,
    /// devices: [Plugged]}`. `name` is the user's, `title` the name the page shows; `side` is the corrected side or ""
    /// and `firmwareSide` the firmware's; `drawnSide` the side it is drawn on, or "".
    fn to_variant(&self) -> QVariant {
        let status_text = words::show(&Message::PortStatus(self.status));
        map([
            ("id", text(self.port.id.as_str())),
            ("viaPorts", list(self.port.via_ports().map(text))),
            ("viaNames", text(&self.via_names())),
            ("usb3", flag(self.usb3())),
            ("external", flag(self.port.is_external())),
            ("dock", flag(self.port.behind_removable_hub)),
            ("lid", flag(self.port.location.is_some_and(|l| l.lid))),
            ("status", text(self.status.key())),
            ("statusText", text(&status_text)),
            ("icon", text(state_icon(self.status.key()))),
            ("name", text(&self.correction.name)),
            ("title", text(&title_text(self))),
            ("contents", text(&contents_text(self))),
            ("buttonText", text(&button_text(self))),
            ("accessibleName", text(&accessible_text(self))),
            (
                "tooltip",
                text(&ports_page(ports_settings::Page::PortTooltip {
                    name: title_text(self),
                    state: status_text,
                })),
            ),
            ("hidden", flag(self.correction.hidden)),
            ("side", text(self.correction.side.map_or("", Side::key))),
            (
                "firmwareSide",
                text(self.firmware_side.map_or("", Side::key)),
            ),
            (
                "firmwareSideText",
                self.firmware_side
                    .map_or_else(|| text(""), |side| say(&Message::PortSide(side))),
            ),
            ("drawnSide", text(self.drawn_side().map_or("", Side::key))),
            ("across", flag(self.drawn_side().is_some_and(Side::across))),
            ("corrected", flag(self.corrected())),
            ("devices", list_of(&self.devices)),
        ])
    }
}

impl ToVariant for Outline {
    /// `{placed, hidden, corrected, sideNames: {left, ..}, sides: {left: [port], ..}, ports, dock, tree, byId: {id: port}}`;
    /// a tree line is `{depth: 0, controller, controllerName}` for a controller and `{depth, port}` for a port.
    fn to_variant(&self) -> QVariant {
        let side_names: QMap<QMapPair_QString_QVariant> = Side::ALL
            .into_iter()
            .map(|side| (QString::from(side.key()), say(&Message::PortSide(side))))
            .collect();
        let sides: QMap<QMapPair_QString_QVariant> = self
            .sides
            .iter()
            .map(|(side, ports)| (QString::from(side.key()), list_of(ports)))
            .collect();
        let tree = self.tree.iter().map(|line| match line {
            Line::Controller(name) => map([
                ("depth", int(0)),
                ("controller", text(name)),
                (
                    "controllerName",
                    text(&ports_page(ports_settings::Page::Controller {
                        place: name.clone(),
                    })),
                ),
            ]),
            Line::Port { depth, entry } => {
                map([("depth", int(*depth)), ("port", entry.to_variant())])
            }
        });
        let by_id: QMap<QMapPair_QString_QVariant> = self
            .entries()
            .map(|entry| (QString::from(entry.port.id.as_str()), entry.to_variant()))
            .collect();
        map([
            ("placed", flag(self.placed())),
            ("corrected", flag(self.corrected())),
            ("byId", QVariant::from(&by_id)),
            ("hidden", int(self.hidden)),
            ("sideNames", QVariant::from(&side_names)),
            ("sides", QVariant::from(&sides)),
            ("ports", list_of(&self.unplaced)),
            ("dock", list_of(&self.docked)),
            ("tree", list(tree)),
        ])
    }
}

/// A layout's name, or the word for one the user did not name.
fn layout_name(name: &str) -> String {
    if name.is_empty() {
        ports_fixed(ports_settings::Fixed::UnnamedLayout)
    } else {
        name.to_owned()
    }
}

impl ToVariant for Layouts {
    /// `{active, names: [..], displayNames: [..], activeName}`, `active` -1 while there is none; a display name is
    /// the word for a layout the user did not name when it has no name, and `activeName` is the active one's.
    fn to_variant(&self) -> QVariant {
        map([
            (
                "active",
                QVariant::from(
                    &self
                        .active_index()
                        .map_or(-1, |at| i32::try_from(at).unwrap_or(-1)),
                ),
            ),
            ("names", list(self.names().map(text))),
            (
                "displayNames",
                list(self.names().map(|name| text(&layout_name(name)))),
            ),
            (
                "activeName",
                text(
                    &self
                        .current()
                        .map_or_else(String::new, |layout| layout_name(&layout.name)),
                ),
            ),
        ])
    }
}

impl ToVariant for BroadRule {
    /// `{rule, kinds: [key..], live}`.
    fn to_variant(&self) -> QVariant {
        map([
            ("rule", text(&self.rule)),
            (
                "kinds",
                list(self.kinds.iter().map(|kind| text(kind.key()))),
            ),
            ("live", flag(self.live)),
        ])
    }
}

impl ToVariant for activity::Entry {
    /// `{time, device, port, event, eventText}`.
    fn to_variant(&self) -> QVariant {
        map([
            ("time", QVariant::from(&self.time)),
            ("device", text(&self.device)),
            ("port", text(&self.port)),
            ("event", text(self.event.key())),
            ("eventText", say(&Message::ActivityEvent(self.event))),
        ])
    }
}

impl ToVariant for DeviceSummary {
    /// `{label, vendor, port, kind, kindName, scope, state, input}`.
    fn to_variant(&self) -> QVariant {
        map([
            ("label", text(&self.label)),
            ("vendor", text(&self.vendor)),
            ("port", text(&self.port)),
            ("kind", text(self.kind.key())),
            ("kindName", say(&Message::DeviceKind(self.kind))),
            ("scope", text(self.scope)),
            ("state", text(self.state)),
            ("input", flag(self.input)),
        ])
    }
}

impl ToVariant for Applied {
    /// `{template, kind, kindName, devices, stale, text}`; `text` says in a sentence what the template does.
    fn to_variant(&self) -> QVariant {
        let sentence = match (self.template, self.kind) {
            ("block", _) => ports_fixed(ports_settings::Fixed::TemplateBlock),
            ("devices", _) => ports_page(ports_settings::Page::TemplateDevices {
                count: self.devices as u64,
            }),
            ("kind", Some(kind)) => ports_page(ports_settings::Page::TemplateKind {
                kind: words::show(&Message::PortKind(kind)),
            }),
            _ => ports_fixed(ports_settings::Fixed::TemplateChanged),
        };
        map([
            ("text", text(&sentence)),
            ("template", text(self.template)),
            ("kind", text(self.kind.map_or("", Kind::key))),
            (
                "kindName",
                self.kind
                    .map_or_else(|| text(""), |kind| say(&Message::PortKind(kind))),
            ),
            ("devices", int(self.devices)),
            ("stale", flag(self.stale)),
        ])
    }
}

/// The kinds a template can allow: `[{key, name}]`.
pub fn port_kinds() -> QVariant {
    list(Kind::ALL.into_iter().map(|kind| {
        map([
            ("key", text(kind.key())),
            ("name", say(&Message::PortKind(kind))),
        ])
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use usbguard_gui_core::activity::Event;

    /// The keys of the JS object `value` holds, sorted.
    fn keys(value: &QVariant) -> Vec<String> {
        let map = value
            .value::<QMap<QMapPair_QString_QVariant>>()
            .expect("a map");
        let mut keys: Vec<String> = map.iter().map(|(key, _)| key.to_string()).collect();
        keys.sort();
        keys
    }

    fn member(value: &QVariant, key: &str) -> QVariant {
        value
            .value::<QMap<QMapPair_QString_QVariant>>()
            .and_then(|map| map.get(&QString::from(key)))
            .expect("a member")
    }

    #[test]
    fn an_activity_entry_has_the_keys_the_page_reads() {
        let entry = activity::Entry {
            time: 7,
            device: "Stick".to_owned(),
            port: "1-2".to_owned(),
            event: Event::Block,
        };
        assert_eq!(
            keys(&entry.to_variant()),
            ["device", "event", "eventText", "port", "time"]
        );
    }

    #[test]
    fn an_outline_has_every_side_even_when_empty() {
        let outline = Outline {
            sides: Side::ALL
                .into_iter()
                .map(|side| (side, Vec::new()))
                .collect(),
            ..Outline::default()
        };
        let variant = outline.to_variant();
        assert_eq!(
            keys(&variant),
            [
                "byId",
                "corrected",
                "dock",
                "hidden",
                "placed",
                "ports",
                "sideNames",
                "sides",
                "tree"
            ]
        );
        assert_eq!(
            keys(&member(&variant, "sides")),
            ["back", "front", "left", "right"]
        );
        assert_eq!(
            keys(&member(&variant, "sideNames")),
            ["back", "front", "left", "right"]
        );
    }

    #[test]
    fn layouts_without_an_active_one_say_minus_one() {
        let variant = Layouts::default().to_variant();
        assert_eq!(
            keys(&variant),
            ["active", "activeName", "displayNames", "names"]
        );
        assert_eq!(member(&variant, "active").value::<i32>(), Some(-1));
    }
}
