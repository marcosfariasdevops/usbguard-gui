//! The one place core's plain values become what the QML reads: a `QVariant` that holds a map (a JS object
//! there) or a list (a JS array), with the names the pages use. Core and the session hand out Rust types and no
//! JSON (#278); a frontend converts them for its toolkit, and this is the KDE frontend's conversion.
//!
//! The words in the values (a port's status, a side's name) are the catalog's, shown by [`crate::text`].

use cxx_qt_lib::{QList, QMap, QMapPair_QString_QVariant, QString, QVariant};
use usbguard_gui_core::activity;
use usbguard_gui_core::desktop::DeviceSummary;
use usbguard_gui_core::ports::templates::{Applied, Kind};
use usbguard_gui_core::ports::{Correction, Entry, Layouts, Line, Outline, Side};
use usbguard_gui_core::rule::BroadRule;
use usbguard_gui_core::text::Message;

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

impl ToVariant for Entry {
    /// `{id, viaPorts, usb3, external, dock, lid, status, statusText, name, hidden, side, firmwareSide,
    /// firmwareSideText, corrected, devices: [{handle, label, state, stateText}]}`; a device's handle is -1
    /// when the daemon does not list it, `side` is the corrected side or "" and `firmwareSide` the firmware's.
    fn to_variant(&self) -> QVariant {
        let devices = self.devices.iter().map(|device| {
            map([
                (
                    "handle",
                    QVariant::from(&device.handle.map_or(-1, i64::from)),
                ),
                ("label", text(&device.label)),
                ("state", text(device.state)),
                ("stateText", say(&Message::device_state_key(device.state))),
            ])
        });
        map([
            ("id", text(self.port.id.as_str())),
            ("viaPorts", list(self.port.via_ports().map(text))),
            ("usb3", flag(self.usb3())),
            ("external", flag(self.port.is_external())),
            ("dock", flag(self.port.behind_removable_hub)),
            ("lid", flag(self.port.location.is_some_and(|l| l.lid))),
            ("status", text(self.status.key())),
            ("statusText", say(&Message::PortStatus(self.status))),
            ("name", text(&self.correction.name)),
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
            ("corrected", flag(self.correction != Correction::default())),
            ("devices", list(devices)),
        ])
    }
}

impl ToVariant for Outline {
    /// `{placed, hidden, sideNames: {left, ..}, sides: {left: [port], ..}, ports, dock, tree}`; a tree line is
    /// `{depth: 0, controller}` for a controller and `{depth, port}` for a port.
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
            Line::Controller(name) => map([("depth", int(0)), ("controller", text(name))]),
            Line::Port { depth, entry } => {
                map([("depth", int(*depth)), ("port", entry.to_variant())])
            }
        });
        map([
            ("placed", flag(self.placed())),
            ("hidden", int(self.hidden)),
            ("sideNames", QVariant::from(&side_names)),
            ("sides", QVariant::from(&sides)),
            ("ports", list_of(&self.unplaced)),
            ("dock", list_of(&self.docked)),
            ("tree", list(tree)),
        ])
    }
}

impl ToVariant for Layouts {
    /// `{active, names: [..]}`, `active` -1 while there is none.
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
    /// `{template, kind, kindName, devices, stale}`.
    fn to_variant(&self) -> QVariant {
        map([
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
        assert_eq!(keys(&variant), ["active", "names"]);
        assert_eq!(member(&variant, "active").value::<i32>(), Some(-1));
    }
}
