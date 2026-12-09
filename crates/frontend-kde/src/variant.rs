//! The one place core's plain values become what the QML reads: a `QVariant` that holds a map (a JS object
//! there) or a list (a JS array), with the names the pages use. Core and the session hand out Rust types and no
//! JSON (#278); a frontend converts them for its toolkit, and this is the KDE frontend's conversion.
//!
//! The words in the values (a port's status, a side's name) are the catalog's, shown by [`crate::text`].

use std::collections::HashMap;

use cxx_qt_lib::{QList, QMap, QMapPair_QString_QVariant, QString, QVariant};
use usbguard_gui_core::active::{BroadLine, BroadLines, ChangeList, ReviewLines};
use usbguard_gui_core::activity;
use usbguard_gui_core::desktop::DeviceSummary;
use usbguard_gui_core::first_run::{Content, Emblem, Piece};
use usbguard_gui_core::ports::templates::{Applied, Kind};
use usbguard_gui_core::ports::{Entry, Layouts, Line, Outline, Plugged, Side};
use usbguard_gui_core::presets::{SaveAllLines, SaveLines};
use usbguard_gui_core::protection;
use usbguard_gui_core::text::{Message, RowText, port_text};

use usbguard_gui_core::text::pages::{Page, ports_settings};
use usbguard_gui_session::{Banner, PortsView, ProtectionView, Tone};

use crate::keys;
use crate::text as words;

/// The rows of a model with `rows` rows whose `roles` changed, as the first and last row and the role list a
/// `dataChanged` takes; `None` for a model with no rows.
pub fn changed_span(rows: usize, roles: &[i32]) -> Option<(i32, i32, QList<i32>)> {
    let last = i32::try_from(rows.checked_sub(1)?).unwrap_or(i32::MAX);
    let mut changed = QList::<i32>::default();
    for role in roles {
        changed.append(*role);
    }
    Some((0, last, changed))
}

/// A value the QML reads as a JS object or array.
pub trait ToVariant {
    fn to_variant(&self) -> QVariant;
}

/// A value of the ports whose rows say what can be asked of a device now, which a device request that waits for its
/// password prompt (`busy`) changes; its [`ToVariant`] is the one with nothing waiting.
pub trait OfferVariant {
    fn variant(&self, busy: bool) -> QVariant;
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

/// A banner as the session says it: `{shown, text, tone, action}`; `tone` is `information`, `warning` or `error`,
/// `action` whether it offers its button. With no banner, `shown` is false and `text` empty.
pub fn banner(banner: Option<&Banner>) -> QVariant {
    map([
        ("shown", flag(banner.is_some())),
        (
            "text",
            banner.map_or_else(|| text(""), |banner| say(&banner.words)),
        ),
        (
            "tone",
            text(keys::tone(
                banner.map_or(Tone::Information, |banner| banner.tone),
            )),
        ),
        ("action", flag(banner.is_some_and(|banner| banner.action))),
    ])
}

/// What the protection menu offers, by the key of each state: `{protected, locked, paused}`, each
/// `{enabled, checked, hint}`; `hint` says why it cannot be chosen, or is empty.
pub fn choices(view: &ProtectionView) -> QVariant {
    map(view.choices().map(|choice| {
        (
            keys::wanted(choice.wanted),
            map([
                ("enabled", flag(choice.enabled)),
                ("checked", flag(choice.checked)),
                ("hint", choice.hint.as_ref().map_or_else(|| text(""), say)),
            ]),
        )
    }))
}

impl ToVariant for Plugged {
    fn to_variant(&self) -> QVariant {
        self.variant(false)
    }
}

impl OfferVariant for Plugged {
    /// `{handle, label, name, stateText, icon, accessibleName, offered, offersAllowAlways, canAllow, canBlock,
    /// canAllowAlways}`; `handle` is -1 when the daemon does not list it and `name` is the label, or the word for
    /// none. `offered` says whether anything can be asked for it, `offersAllowAlways` whether Allow always is among
    /// it, and the three after them whether each action takes a click now, as core says (`Plugged::offer`).
    fn variant(&self, busy: bool) -> QVariant {
        let state_text = words::show(&Message::plugged_state(self.state));
        let offer = self.offer(busy);
        map([
            ("offered", flag(offer.is_some())),
            (
                "offersAllowAlways",
                flag(offer.is_some_and(|offer| offer.always_offered)),
            ),
            ("canAllow", flag(offer.is_some_and(|offer| offer.allow))),
            ("canBlock", flag(offer.is_some_and(|offer| offer.block))),
            (
                "canAllowAlways",
                flag(offer.is_some_and(|offer| offer.allow_always)),
            ),
            ("handle", QVariant::from(&self.handle.map_or(-1, i64::from))),
            ("label", text(&self.label)),
            ("name", text(&port_text::device_name(&self.label))),
            ("stateText", text(&state_text)),
            ("icon", text(self.icon())),
            (
                "accessibleName",
                say(&Message::port_device_accessible(&self.label, &state_text)),
            ),
        ])
    }
}

impl ToVariant for Entry {
    fn to_variant(&self) -> QVariant {
        self.variant(false)
    }
}

impl OfferVariant for Entry {
    /// `{id, viaNames, lid, status, statusText, icon, name, title, contents, facts,
    /// buttonText, accessibleName, tooltip, hidden, side, firmwareSide, firmwareSideText, drawnSide, corrected,
    /// devices: [Plugged]}`. `name` is the user's, `title` the name the page shows and `facts` the line a list shows
    /// under what is in the port (`Message::port_facts`); `side` is the corrected side or "" and `firmwareSide` the
    /// firmware's; `drawnSide` the side it is drawn on, or "".
    fn variant(&self, busy: bool) -> QVariant {
        map([
            ("facts", say(&Message::port_facts(self))),
            ("id", text(self.port.id.as_str())),
            ("viaNames", text(&self.via_names())),
            ("lid", flag(self.port.location.is_some_and(|l| l.lid))),
            ("status", text(keys::status(self.status))),
            ("statusText", say(&Message::PortStatus(self.status))),
            ("icon", text(self.status.icon())),
            ("name", text(&self.correction.name)),
            ("title", text(&port_text::port_title(self))),
            ("contents", text(&port_text::port_contents(self))),
            ("buttonText", text(&port_text::port_button(self))),
            ("accessibleName", say(&Message::port_accessible(self))),
            ("tooltip", say(&Message::port_tooltip(self))),
            ("hidden", flag(self.correction.hidden)),
            ("side", text(self.correction.side.map_or("", keys::side))),
            (
                "firmwareSide",
                text(self.firmware_side.map_or("", keys::side)),
            ),
            (
                "firmwareSideText",
                self.firmware_side
                    .map_or_else(|| text(""), |side| say(&Message::PortSide(side))),
            ),
            ("drawnSide", text(self.drawn_side().map_or("", keys::side))),
            ("across", flag(self.drawn_side().is_some_and(Side::across))),
            ("corrected", flag(self.corrected())),
            (
                "devices",
                list(self.devices.iter().map(|device| device.variant(busy))),
            ),
        ])
    }
}

impl ToVariant for Outline {
    fn to_variant(&self) -> QVariant {
        self.variant(false)
    }
}

impl OfferVariant for Outline {
    /// `{placed, hidden, corrected, sideNames: {left, ..}, sides: {left: [port], ..}, ports, dock, tree, byId: {id: port}}`;
    /// a tree line is `{depth: 0, controller, controllerName}` for a controller and `{depth, port}` for a port.
    fn variant(&self, busy: bool) -> QVariant {
        let side_names: QMap<QMapPair_QString_QVariant> = Side::ALL
            .into_iter()
            .map(|side| {
                (
                    QString::from(keys::side(side)),
                    say(&Message::PortSide(side)),
                )
            })
            .collect();
        // every port is in the tree: its variant is made once and shared by the lists
        let built: HashMap<&str, QVariant> = self
            .entries()
            .map(|entry| (entry.port.id.as_str(), entry.variant(busy)))
            .collect();
        let of = |entry: &Entry| {
            built
                .get(entry.port.id.as_str())
                .cloned()
                .unwrap_or_default()
        };
        let sides: QMap<QMapPair_QString_QVariant> = self
            .sides
            .iter()
            .map(|(side, ports)| (QString::from(keys::side(*side)), list(ports.iter().map(of))))
            .collect();
        let tree = self.tree.iter().map(|line| match line {
            Line::Controller(name) => map([
                ("depth", int(0)),
                ("controller", text(name)),
                ("controllerName", say(&Message::port_controller(name))),
            ]),
            Line::Port { depth, entry } => map([("depth", int(*depth)), ("port", of(entry))]),
        });
        let by_id: QMap<QMapPair_QString_QVariant> = built
            .iter()
            .map(|(id, port)| (QString::from(*id), port.clone()))
            .collect();
        map([
            ("placed", flag(self.placed())),
            ("corrected", flag(self.corrected())),
            ("byId", QVariant::from(&by_id)),
            ("hidden", int(self.hidden)),
            ("sideNames", QVariant::from(&side_names)),
            ("sides", QVariant::from(&sides)),
            ("ports", list(self.unplaced.iter().map(of))),
            ("dock", list(self.docked.iter().map(of))),
            ("tree", list(tree)),
        ])
    }
}

impl ToVariant for Layouts {
    /// `{active, hasLayout, names: [..], choices: [..], activeName}`, `active` -1 while there is none. `hasLayout`
    /// says whether there is a layout to switch from, duplicate, rename or delete, and `choices` is what the list of
    /// layouts shows, each layout by the name the page shows for it, as core says (`Layouts::has_layout`,
    /// `port_text::layout_choices`); `activeName` is the active one's.
    fn to_variant(&self) -> QVariant {
        map([
            ("hasLayout", flag(self.has_layout())),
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
                "choices",
                list(
                    port_text::layout_choices(self)
                        .iter()
                        .map(|name| text(name)),
                ),
            ),
            (
                "activeName",
                text(
                    &self
                        .current()
                        .map_or_else(String::new, |layout| port_text::layout_name(&layout.name)),
                ),
            ),
        ])
    }
}

/// A line that may not show: `{shown, text}`.
fn optional(message: Option<&Message>) -> QVariant {
    map([
        ("shown", flag(message.is_some())),
        ("text", message.map_or_else(|| text(""), say)),
    ])
}

impl ToVariant for ChangeList {
    /// `{heading, rules}`, the rules one per line in one text: a long list is one item for the QML, not one per rule.
    fn to_variant(&self) -> QVariant {
        map([
            ("heading", say(&self.heading)),
            ("rules", text(&self.rules.join("\n"))),
        ])
    }
}

impl ToVariant for BroadLine {
    /// `{rule, inPolicy: {shown, text}, why}`.
    fn to_variant(&self) -> QVariant {
        map([
            ("rule", text(&self.rule)),
            ("inPolicy", optional(self.in_policy.as_ref())),
            ("why", say(&self.why)),
        ])
    }
}

/// The broad rules of a review, or the same with nothing shown: `{shown, heading, intro, rules, more: {shown, text}}`.
pub fn broad_lines(lines: Option<&BroadLines>) -> QVariant {
    let Some(lines) = lines else {
        return map([("shown", flag(false)), ("rules", list([]))]);
    };
    map([
        ("shown", flag(true)),
        ("heading", say(&lines.heading)),
        ("intro", say(&lines.intro)),
        ("rules", list_of(&lines.rules)),
        ("more", optional(lines.more.as_ref())),
    ])
}

impl ToVariant for ReviewLines {
    /// `{lockout, held: [text], broad, changes: [{heading, rules}], removesEverything}`, `lockout` and
    /// `removesEverything` as `{shown, text}`, `broad` as [`broad_lines`].
    fn to_variant(&self) -> QVariant {
        map([
            ("lockout", optional(self.lockout.as_ref())),
            ("held", list(self.held.iter().map(say))),
            ("broad", broad_lines(self.broad.as_ref())),
            ("changes", list_of(&self.changes)),
            (
                "removesEverything",
                optional(self.removes_everything.as_ref()),
            ),
        ])
    }
}

impl ToVariant for SaveLines {
    /// `{intro, changes: [{heading, rules}]}`.
    fn to_variant(&self) -> QVariant {
        map([
            ("intro", say(&self.intro)),
            ("changes", list_of(&self.changes)),
        ])
    }
}

impl ToVariant for SaveAllLines {
    /// `{intro, presets: [text]}`.
    fn to_variant(&self) -> QVariant {
        map([
            ("intro", say(&self.intro)),
            ("presets", list(self.presets.iter().map(say))),
        ])
    }
}

impl ToVariant for activity::Entry {
    /// `{time, title, port, event, eventText}`; `title` is what heads the entry, the device or the words for one without
    /// a name.
    fn to_variant(&self) -> QVariant {
        map([
            ("time", QVariant::from(&self.time)),
            ("title", text(&words::row(&RowText::activity_title(self)))),
            ("port", text(&self.port)),
            ("event", text(keys::activity_event(self.event))),
            ("eventText", say(&Message::ActivityEvent(self.event))),
        ])
    }
}

impl ToVariant for DeviceSummary {
    /// `{label, sentenceName, vendor, port, kind, kindName, input}`; `sentenceName` is how a sentence names it.
    fn to_variant(&self) -> QVariant {
        map([
            ("label", text(&self.label)),
            (
                "sentenceName",
                text(&words::row(&RowText::device_in_sentence(&self.label))),
            ),
            ("vendor", text(&self.vendor)),
            ("port", text(&self.port)),
            ("kind", text(keys::device_kind(self.kind))),
            ("kindName", say(&Message::DeviceKind(self.kind))),
            ("input", flag(self.input)),
        ])
    }
}

impl ToVariant for Applied {
    /// `{template, kind, kindName, devices, stale, text}`; `text` says in a sentence what the template does.
    fn to_variant(&self) -> QVariant {
        map([
            ("text", say(&Message::template_sentence(self))),
            ("kind", text(self.kind.map_or("", keys::port_kind))),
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

/// What each port's dialog says beside what is plugged into it, by the port's id: `{id: {template, rules}}`. `template`
/// is the template the port has in the active preset (`Applied`), null for none; `rules` is the rules of the policy
/// that name the port, each a line that says what it does and the device or its text.
pub fn port_details(view: &PortsView) -> QVariant {
    let by_id: QMap<QMapPair_QString_QVariant> = view
        .details
        .iter()
        .map(|detail| {
            let rules = detail.rules.iter().map(|row| {
                say(&Message::Page(Page::PortsSettings(
                    ports_settings::Page::RuleLine {
                        target: words::show(&Message::rule_target(row.target)),
                        rule: row.line_label().to_owned(),
                    },
                )))
            });
            let said = map([
                (
                    "template",
                    detail
                        .template
                        .as_ref()
                        .map_or_else(QVariant::default, ToVariant::to_variant),
                ),
                ("rules", list(rules)),
            ]);
            (QString::from(detail.port.as_str()), said)
        })
        .collect();
    QVariant::from(&by_id)
}

/// The kinds a template can allow: `[{key, name, warning}]`, `warning` what core warns of before a port is kept to the
/// kind, empty for none.
pub fn port_kinds() -> QVariant {
    list(Kind::ALL.into_iter().map(|kind| {
        map([
            ("key", text(keys::port_kind(kind))),
            ("name", say(&Message::PortKind(kind))),
            (
                "warning",
                Message::kind_warning(kind)
                    .as_ref()
                    .map_or_else(|| text(""), say),
            ),
        ])
    }))
}

/// The lengths Paused offers: `[{minutes, text, chosen}]`, `chosen` the one chosen at first, all core's.
pub fn pause_choices() -> QVariant {
    list(protection::pause_choices().map(|choice| {
        map([
            (
                "minutes",
                QVariant::from(&i32::try_from(choice.minutes).unwrap_or(i32::MAX)),
            ),
            ("text", say(&choice.words())),
            ("chosen", flag(choice.default)),
        ])
    }))
}

/// The name of the icon theme's icon for what a guide page's emblem stands for.
const fn emblem_icon(emblem: Emblem) -> &'static str {
    match emblem {
        Emblem::Install => "system-software-install",
        Emblem::Start => "system-run",
        Emblem::Warning => "dialog-warning",
    }
}

impl ToVariant for Piece {
    /// `{label, command, line}`: a command to copy with what it is for (`label` empty when it does not say), or a
    /// line of text; the strings of the other one are empty.
    fn to_variant(&self) -> QVariant {
        let (label, command, line) = match self {
            Self::Command { label, command } => (
                label.as_ref().map_or_else(|| text(""), say),
                text(command),
                text(""),
            ),
            Self::Line(line) => (text(""), text(""), say(line)),
        };
        map([("label", label), ("command", command), ("line", line)])
    }
}

impl ToVariant for Content {
    /// `{title, icon, heading, explanation, pieces: [Piece]}`, the words finished and `icon` a name of the icon theme.
    fn to_variant(&self) -> QVariant {
        map([
            ("title", say(&self.title)),
            ("icon", text(emblem_icon(self.emblem))),
            ("heading", say(&self.heading)),
            ("explanation", say(&self.explanation)),
            ("pieces", list_of(&self.pieces)),
        ])
    }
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
            ["event", "eventText", "port", "time", "title"]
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
    fn a_ports_dialog_has_its_template_and_the_rules_that_name_it() {
        use usbguard_gui_core::devices::UsbIds;
        use usbguard_gui_core::ports::PortId;
        use usbguard_gui_core::ports::templates::Shape;
        use usbguard_gui_session::PortDetail;
        use usbguard_gui_session::{RuleId, RuleLine};

        let rule = "block via-port \"1-1\"";
        let rules = usbguard_gui_core::rules_view::rows(
            &[RuleLine {
                id: RuleId(1),
                text: rule.to_owned(),
                rule: usbguard_gui_core::rule::parse_rule(rule),
            }],
            &UsbIds::default(),
        );
        let detail = |id: &str, template, rules| PortDetail {
            port: PortId::from_string(id.to_owned()),
            template,
            rules,
        };
        let applied = Applied {
            template: Shape::Block,
            kind: None,
            devices: 0,
            stale: false,
        };
        let view = PortsView {
            details: vec![
                detail("a", Some(applied), rules),
                detail("b", None, Vec::new()),
            ],
            ..PortsView::default()
        };
        let variant = port_details(&view);
        assert_eq!(keys(&variant), ["a", "b"]);
        let a = member(&variant, "a");
        assert_eq!(keys(&a), ["rules", "template"]);
        assert!(member(&a, "template").is_valid());
        let lines = member(&a, "rules")
            .value::<QList<QVariant>>()
            .expect("a list");
        assert_eq!(lines.len(), 1);
        let b = member(&variant, "b");
        assert!(!member(&b, "template").is_valid(), "null for no template");
        let none = member(&b, "rules")
            .value::<QList<QVariant>>()
            .expect("a list");
        assert_eq!(none.len(), 0);
    }

    #[test]
    fn layouts_without_an_active_one_say_minus_one() {
        let variant = Layouts::default().to_variant();
        assert_eq!(
            keys(&variant),
            ["active", "activeName", "choices", "hasLayout", "names"]
        );
        assert_eq!(member(&variant, "active").value::<i32>(), Some(-1));
        assert_eq!(member(&variant, "hasLayout").value::<bool>(), Some(false));
        // the list still has its one line, which says where the ports are
        let choices = member(&variant, "choices")
            .value::<QList<QVariant>>()
            .expect("a list");
        assert_eq!(choices.len(), 1);
    }

    fn entry() -> Entry {
        use usbguard_gui_core::ports::{ConnectType, Correction, Half, Port, PortId, Status};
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
            status: Status::Allowed,
            devices: vec![Plugged {
                handle: None,
                label: String::new(),
                state: Some(usbguard_gui_session::DeviceTarget::Allow),
                unreadable: false,
            }],
            correction: Correction {
                side: Some(Side::Back),
                ..Correction::default()
            },
            firmware_side: None,
        }
    }

    fn string(value: &QVariant, key: &str) -> String {
        member(value, key)
            .value::<QString>()
            .map(|text| text.to_string())
            .expect("a string")
    }

    #[test]
    fn a_port_has_the_keys_the_page_reads_and_their_values() {
        let variant = entry().to_variant();
        assert_eq!(
            keys(&variant),
            [
                "accessibleName",
                "across",
                "buttonText",
                "contents",
                "corrected",
                "devices",
                "drawnSide",
                "facts",
                "firmwareSide",
                "firmwareSideText",
                "hidden",
                "icon",
                "id",
                "lid",
                "name",
                "side",
                "status",
                "statusText",
                "title",
                "tooltip",
                "viaNames"
            ]
        );
        assert_eq!(string(&variant, "icon"), "emblem-success");
        assert_eq!(string(&variant, "viaNames"), "1-1, 2-1");
        assert_eq!(string(&variant, "drawnSide"), "back");
        assert_eq!(member(&variant, "across").value::<bool>(), Some(true));
        // the words are the catalog's, in the language of the test's environment
        for key in [
            "title",
            "facts",
            "contents",
            "buttonText",
            "accessibleName",
            "tooltip",
        ] {
            assert_ne!(string(&variant, key), "", "{key}");
        }
        assert_eq!(string(&variant, "buttonText"), string(&variant, "contents"));
        assert!(string(&variant, "title").contains("1-1, 2-1"));
    }

    #[test]
    fn a_guide_page_has_the_keys_the_page_reads_and_its_pieces_in_core_s_order() {
        use usbguard_gui_core::first_run::{Explained, commands};
        let pieces_of = |variant: &QVariant| -> Vec<QVariant> {
            member(variant, "pieces")
                .value::<QList<QVariant>>()
                .expect("a list")
                .iter()
                .cloned()
                .collect()
        };
        for explained in Explained::ALL {
            let variant = explained.content().to_variant();
            assert_eq!(
                keys(&variant),
                ["explanation", "heading", "icon", "pieces", "title"]
            );
            for key in ["explanation", "heading", "icon", "title"] {
                assert_ne!(string(&variant, key), "", "{explained:?} {key}");
            }
            for piece in pieces_of(&variant) {
                assert_eq!(keys(&piece), ["command", "label", "line"]);
                // a piece is a command or a line, never both
                assert_ne!(
                    string(&piece, "command").is_empty(),
                    string(&piece, "line").is_empty()
                );
            }
        }
        let variant = Explained::NotRunning.content().to_variant();
        assert_eq!(string(&variant, "icon"), "system-run");
        let pieces = pieces_of(&variant);
        let commands: Vec<String> = pieces
            .iter()
            .map(|piece| string(piece, "command"))
            .collect();
        assert_eq!(commands, [commands::SETUP, "", commands::DIAGNOSE]);
        assert_ne!(string(&pieces[0], "label"), "");
        assert_eq!(
            string(&pieces[2], "label"),
            "",
            "it says what it is for above"
        );
    }

    #[test]
    fn only_the_kind_core_warns_of_has_a_warning() {
        let kinds = port_kinds().value::<QList<QVariant>>().expect("a list");
        let warned: Vec<String> = kinds
            .iter()
            .filter(|kind| !string(kind, "warning").is_empty())
            .map(|kind| string(kind, "key"))
            .collect();
        assert_eq!(warned, ["input"]);
    }

    #[test]
    fn a_device_in_a_port_has_the_keys_the_page_reads_and_their_values() {
        let variant = entry().devices[0].to_variant();
        assert_eq!(
            keys(&variant),
            [
                "accessibleName",
                "canAllow",
                "canAllowAlways",
                "canBlock",
                "handle",
                "icon",
                "label",
                "name",
                "offered",
                "offersAllowAlways",
                "stateText"
            ]
        );
        assert_ne!(string(&variant, "name"), "");
        assert_eq!(string(&variant, "icon"), "emblem-success");
        assert!(string(&variant, "accessibleName").contains(&string(&variant, "name")));
        // nothing can be asked for a device the daemon does not list
        let flag = |variant: &QVariant, key: &str| member(variant, key).value::<bool>();
        assert_eq!(flag(&variant, "offered"), Some(false));
        assert_eq!(flag(&variant, "canBlock"), Some(false));
        // what a listed one offers is core's: no Allow for one allowed already, nothing while a request waits
        let mut listed = entry().devices[0].clone();
        listed.handle = Some(7);
        let idle = listed.variant(false);
        assert_eq!(flag(&idle, "offered"), Some(true));
        assert_eq!(flag(&idle, "canAllow"), Some(false));
        assert_eq!(flag(&idle, "canBlock"), Some(true));
        assert_eq!(flag(&idle, "canAllowAlways"), Some(true));
        assert_eq!(flag(&idle, "offersAllowAlways"), Some(true));
        // Allow always is not offered for one this app cannot read
        let mut unreadable = listed.clone();
        unreadable.unreadable = true;
        let unreadable = unreadable.variant(false);
        assert_eq!(flag(&unreadable, "offersAllowAlways"), Some(false));
        assert_eq!(flag(&unreadable, "canAllowAlways"), Some(false));
        assert_eq!(flag(&unreadable, "canBlock"), Some(true));
        let waiting = listed.variant(true);
        assert_eq!(flag(&waiting, "offered"), Some(true));
        assert_eq!(flag(&waiting, "canBlock"), Some(false));
        assert_eq!(flag(&waiting, "canAllowAlways"), Some(false));
    }
}
