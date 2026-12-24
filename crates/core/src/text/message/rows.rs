//! What heads a row of a list and the line that names its maker, for a connected device, a rule, a device of the
//! first run's list and an entry of the activity, and how a sentence names a device or a rule: the device's or the
//! rule's own text where it has one, else the words for one that has none.

use super::Message;
use super::pages::{Fixed, Page, devices, guide, presets};
use crate::activity::Entry;
use crate::devices::{Group, Link, Row as Device};
use crate::first_run::Candidate;
use crate::policy::Scope;
use crate::rules_view::{Reach, Row as Rule};
use crate::text::Value;

/// A line of a row: text of the device's or the rule's own, shown as it is, or words of the catalog, which a frontend
/// shows in its form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RowText {
    /// The device's or the rule's own text, safe to show; empty when there is nothing to say.
    Own(String),
    Words(Message),
}

/// The page a rule's row is on, which decides the group its words are of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RulePage {
    /// The Rules page: the daemon's rules.
    Rules,
    /// The page of a preset's rules.
    Preset,
}

impl From<RowText> for Value {
    /// The device's or the rule's own text as it is, the catalog's words finished in the same language.
    fn from(text: RowText) -> Self {
        match text {
            RowText::Own(text) => Self::Plain(text),
            RowText::Words(message) => message.into(),
        }
    }
}

impl RowText {
    /// The line as text: its own as it is, its words through `show`, the frontend's form of a message.
    #[must_use]
    pub fn shown(&self, show: impl FnOnce(&Message) -> String) -> String {
        match self {
            Self::Own(text) => text.clone(),
            Self::Words(message) => show(message),
        }
    }

    /// What heads a device's row: its name, else its ID, else that it has no name; a device this app cannot read is
    /// called that.
    #[must_use]
    pub fn device_title(row: &Device) -> Self {
        if row.unreadable {
            Self::devices(devices::Fixed::UnreadableDevice)
        } else if row.label().is_empty() {
            Self::devices(devices::Fixed::UnnamedDevice)
        } else {
            Self::Own(row.label().to_owned())
        }
    }

    /// Who made a device: its maker with its ID, the ID alone when the maker is not known, and for a device this app
    /// cannot read the daemon's text.
    #[must_use]
    pub fn device_maker(row: &Device) -> Self {
        if row.unreadable {
            return Self::Own(row.name.clone());
        }
        let maker = row.maker();
        if maker.is_empty() {
            Self::Own(row.id.clone())
        } else {
            Self::Words(Message::Page(Page::Devices(devices::Page::MakerAndId {
                maker,
                id: row.id.clone(),
            })))
        }
    }

    /// What heads a rule's row on `page`: that it matches every device, the name or the ID it names, else that it is
    /// about the devices that match it; on the Rules page a rule this app cannot read is called that.
    #[must_use]
    pub fn rule_title(row: &Rule, page: RulePage) -> Self {
        let (every, matching) = match page {
            RulePage::Rules => (
                Fixed::Devices(devices::Fixed::EveryDevice),
                Fixed::Devices(devices::Fixed::MatchingDevices),
            ),
            RulePage::Preset => (
                Fixed::Presets(presets::Fixed::EveryDevice),
                Fixed::Presets(presets::Fixed::MatchingDevices),
            ),
        };
        if page == RulePage::Rules && !row.readable() {
            Self::devices(devices::Fixed::RuleNotUnderstood)
        } else if row.reach == Reach::EveryDevice {
            Self::Words(Message::Fixed(every))
        } else if row.label().is_empty() {
            Self::Words(Message::Fixed(matching))
        } else {
            Self::Own(row.label().to_owned())
        }
    }

    /// The line that names the maker of the device a rule on `page` names, with its ID; the ID alone when the maker
    /// is not known.
    #[must_use]
    pub fn rule_maker(row: &Rule, page: RulePage) -> Self {
        let maker = row.maker();
        if maker.is_empty() {
            return Self::Own(row.device_id.clone());
        }
        let id = row.device_id.clone();
        Self::Words(Message::Page(match page {
            RulePage::Rules => Page::Devices(devices::Page::MakerAndId { maker, id }),
            RulePage::Preset => Page::Presets(presets::Page::Maker { maker, id }),
        }))
    }

    /// What a rule's row on the Rules page says the rule does: what it does with which devices, and for a rule this
    /// app cannot read why not, in the parser's words.
    #[must_use]
    pub fn rule_decision(row: &Rule) -> Self {
        if row.readable() {
            Self::Words(Message::Page(Page::Devices(devices::Page::RuleDecision {
                target: row.target,
                reach: row.reach,
            })))
        } else {
            Self::Own(row.problem.clone())
        }
    }

    /// What heads a device of the first run's list: its name, else its ID, else that it has no name.
    #[must_use]
    pub fn candidate_title(candidate: &Candidate) -> Self {
        if candidate.row.label().is_empty() {
            Self::Words(Message::Fixed(Fixed::Guide(guide::Fixed::UnnamedDevice)))
        } else {
            Self::Own(candidate.row.label().to_owned())
        }
    }

    /// The line that names the maker of a device of the first run's list, with its ID; the ID alone when the maker
    /// is not known.
    #[must_use]
    pub fn candidate_maker(candidate: &Candidate) -> Self {
        let maker = candidate.maker();
        if maker.is_empty() {
            Self::Own(candidate.row.id.clone())
        } else {
            Self::Words(Message::Page(Page::Guide(guide::Page::Maker {
                maker,
                id: candidate.row.id.clone(),
            })))
        }
    }

    /// How a sentence names a device with this `label` ([`Device::label`]): the label, else the words for a device
    /// without a name.
    #[must_use]
    pub fn device_in_sentence(label: &str) -> Self {
        Self::own_or(label, || Message::DeviceWithoutName)
    }

    /// How a sentence of `page` names a rule with this `label` ([`Rule::label`]), as the question before a delete
    /// does: the label, else the words for a rule that names no device.
    #[must_use]
    pub fn rule_in_sentence(label: &str, page: RulePage) -> Self {
        Self::own_or(label, || {
            Message::Fixed(match page {
                RulePage::Rules => Fixed::Devices(devices::Fixed::ThisRule),
                RulePage::Preset => Fixed::Presets(presets::Fixed::ThisRule),
            })
        })
    }

    /// How what came of deleting a rule names it ([`Message::removal_outcome`]): its `label`, else the words for a
    /// rule without a name.
    #[must_use]
    pub fn rule_in_outcome(label: &str) -> Self {
        Self::own_or(label, || Message::RuleWithoutName)
    }

    /// What heads an entry of the activity: the device as the entry names it, else that it has no name.
    #[must_use]
    pub fn activity_title(entry: &Entry) -> Self {
        Self::own_or(&entry.device, || {
            Message::Fixed(Fixed::Devices(devices::Fixed::UnnamedDevice))
        })
    }

    fn own_or(text: &str, words: impl FnOnce() -> Message) -> Self {
        if text.is_empty() {
            Self::Words(words())
        } else {
            Self::Own(text.to_owned())
        }
    }

    const fn devices(fixed: devices::Fixed) -> Self {
        Self::Words(Message::Fixed(Fixed::Devices(fixed)))
    }
}

/// `text` as the first fact of a line, or none when it says nothing.
fn said(text: RowText) -> Vec<Value> {
    if text == RowText::Own(String::new()) {
        Vec::new()
    } else {
        vec![text.into()]
    }
}

/// The fact that says a device or a rule is in `port`.
fn port_fact(port: &str) -> Value {
    Message::Page(Page::Devices(devices::Page::Port {
        port: port.to_owned(),
    }))
    .into()
}

impl Message {
    /// What a connected device's kinds are called: its [`Device::kind`], and the others it also is.
    #[must_use]
    pub fn device_kinds(row: &Device) -> Self {
        Self::DeviceKinds {
            kind: row.kind(),
            also: row.kinds.iter().skip(1).copied().collect(),
        }
    }

    /// What a device's row on the Devices page says under its name, in one line: its maker with its ID
    /// ([`RowText::device_maker`]), its kinds, how it is connected when it is not simply plugged into the computer, and
    /// its port when it has one.
    #[must_use]
    pub fn device_details(row: &Device) -> Self {
        let mut parts = said(RowText::device_maker(row));
        parts.push(Self::device_kinds(row).into());
        if row.link != Link::Computer
            && let Some(link) = Self::link(&row.link)
        {
            parts.push(link.into());
        }
        if !row.port.is_empty() {
            parts.push(port_fact(&row.port));
        }
        Self::Facts(parts)
    }

    /// The accessible name of a device of the first run's list: what heads it ([`RowText::candidate_title`]), its kind,
    /// its port and what is called out about it, if anything ([`Message::call_out`]).
    #[must_use]
    pub fn candidate_accessible(candidate: &Candidate) -> Self {
        Self::Page(Page::Guide(guide::Page::Device(Box::new(
            guide::DeviceNamed {
                name: RowText::candidate_title(candidate).into(),
                kind: Self::DeviceKind(candidate.row.kind()).into(),
                port: candidate.row.port.clone(),
                call_out: candidate.call_out().map(|note| Self::call_out(note).into()),
            },
        ))))
    }

    /// What a device of the first run's list says under its name besides its maker, in one line: its kind and its
    /// port when it has one.
    #[must_use]
    pub fn candidate_details(candidate: &Candidate) -> Self {
        let row = &candidate.row;
        let mut parts: Vec<Value> = vec![Self::DeviceKind(row.kind()).into()];
        if !row.port.is_empty() {
            parts.push(port_fact(&row.port));
        }
        Self::Facts(parts)
    }

    /// What a rule's row on the Rules page says besides its decision, in one line: the maker and the ID it names
    /// ([`RowText::rule_maker`]), the port it names, the kinds of device it is for, that a condition decides it, and
    /// its comment. `None` when it has none of them, and no ID that heads the row already ([`RowText::rule_title`]).
    #[must_use]
    pub fn rule_details(row: &Rule) -> Option<Self> {
        let maker = RowText::rule_maker(row, RulePage::Rules);
        let mut parts = if maker == RowText::rule_title(row, RulePage::Rules) {
            Vec::new()
        } else {
            said(maker)
        };
        if !row.port.is_empty() {
            parts.push(port_fact(&row.port));
        }
        if !row.kinds.is_empty() {
            parts.push(Value::List(
                row.kinds.iter().copied().map(Self::DeviceKind).collect(),
            ));
        }
        if row.conditional {
            parts.push(Self::Fixed(Fixed::Devices(devices::Fixed::UnderCondition)).into());
        }
        if !row.comment.is_empty() {
            parts.push(row.comment.as_str().into());
        }
        (!parts.is_empty()).then_some(Self::Facts(parts))
    }

    /// What an entry of the activity says under what happened, in one line: the `port` the device was in, when one
    /// was recorded, and `time`, when it was, as the frontend writes a date and a clock time (empty when it cannot).
    #[must_use]
    pub fn activity_details(port: &str, time: &str) -> Self {
        let mut parts: Vec<Value> = Vec::new();
        if !port.is_empty() {
            parts.push(port_fact(port));
        }
        if !time.is_empty() {
            parts.push(time.into());
        }
        Self::Facts(parts)
    }

    /// What an entry of the activity says under what heads it, in one line: what happened, and the port the device was
    /// in, when one was recorded. When it was stands beside it, under the heading of its day.
    #[must_use]
    pub fn activity_line(entry: &Entry) -> Self {
        let mut parts: Vec<Value> = vec![Self::ActivityEvent(entry.event).into()];
        if !entry.port.is_empty() {
            parts.push(port_fact(&entry.port));
        }
        Self::Facts(parts)
    }

    /// The heading of a group of the devices list: its name and how many devices are in it.
    #[must_use]
    pub fn device_group(group: Group, rows: &[Device]) -> Self {
        Self::Page(Page::Devices(devices::Page::DeviceGroup {
            group,
            count: u64::try_from(group.count(rows)).unwrap_or(u64::MAX),
        }))
    }

    /// What a rule's row in a preset's list says the rule does: what it does with which devices, in the words the
    /// Rules page says it with.
    #[must_use]
    pub const fn preset_rule_decision(row: &Rule) -> Self {
        Self::Page(Page::Devices(devices::Page::RuleDecision {
            target: row.target,
            reach: row.reach,
        }))
    }

    /// What a rule's row in a preset's list says besides its decision, in one line: that it is `disabled`, the port
    /// it names, the kinds of device it is for, that a condition decides it, and its comment. `None` when it has
    /// none of them.
    #[must_use]
    pub fn preset_rule_details(row: &Rule, disabled: bool) -> Option<Self> {
        let mut parts: Vec<Value> = Vec::new();
        if disabled {
            parts.push(Self::Fixed(Fixed::Presets(presets::Fixed::Disabled)).into());
        }
        if !row.port.is_empty() {
            parts.push(
                Self::Page(Page::Presets(presets::Page::Port {
                    port: row.port.clone(),
                }))
                .into(),
            );
        }
        if !row.kinds.is_empty() {
            parts.push(Value::List(
                row.kinds.iter().copied().map(Self::DeviceKind).collect(),
            ));
        }
        if row.conditional {
            parts.push(Self::Fixed(Fixed::Presets(presets::Fixed::Conditional)).into());
        }
        if !row.comment.is_empty() {
            parts.push(row.comment.as_str().into());
        }
        (!parts.is_empty()).then_some(Self::Facts(parts))
    }

    /// The accessible name of a device's row on the Devices page: what heads it ([`RowText::device_title`]), its kinds
    /// ([`Message::device_kinds`]), how it is connected when the daemon says, its port and its state.
    #[must_use]
    pub fn device_accessible(row: &Device) -> Self {
        Self::Page(Page::Devices(devices::Page::DeviceAccessible(Box::new(
            devices::DeviceNamed {
                title: RowText::device_title(row).into(),
                kinds: Self::device_kinds(row).into(),
                link: Self::link(&row.link).map(Value::from),
                port: row.port.clone(),
                state: Self::DeviceState(row.state).into(),
            },
        ))))
    }

    /// The accessible name of a rule's row on the Rules page, the rule at `position` in the policy (from 1): its
    /// place, what heads the row ([`RowText::rule_title`]) and what the rule does ([`RowText::rule_decision`]).
    #[must_use]
    pub fn rule_accessible(row: &Rule, position: usize) -> Self {
        Self::Page(Page::Devices(devices::Page::RuleAccessible {
            position: u64::try_from(position).unwrap_or(u64::MAX),
            title: RowText::rule_title(row, RulePage::Rules).into(),
            decision: RowText::rule_decision(row).into(),
        }))
    }

    /// The accessible name of a rule's row in a preset's list, the rule at `position` in its order (from 1): its
    /// place, what heads the row, what the rule does ([`Message::preset_rule_decision`]) and that it is `disabled`.
    #[must_use]
    pub fn preset_rule_accessible(row: &Rule, position: usize, disabled: bool) -> Self {
        Self::Page(Page::Presets(presets::Page::RuleAccessible {
            position: u64::try_from(position).unwrap_or(u64::MAX),
            title: RowText::rule_title(row, RulePage::Preset).into(),
            decision: Self::preset_rule_decision(row).into(),
            disabled,
        }))
    }

    /// The accessible name of an entry of the activity: what heads it ([`RowText::activity_title`]), what happened,
    /// and its line ([`Message::activity_details`]), with `time` as the frontend writes a date and a clock time.
    #[must_use]
    pub fn activity_accessible(entry: &Entry, time: &str) -> Self {
        Self::Page(Page::Devices(devices::Page::ActivityAccessible {
            title: RowText::activity_title(entry).into(),
            event: entry.event,
            details: Self::activity_details(&entry.port, time).into(),
        }))
    }

    /// What Allow always's question says of the rule it writes for the device of `row`, which a sentence names
    /// `device` ([`RowText::device_in_sentence`]): only in the device's port when the user ticked that (`only_port`),
    /// else any device of the model when the device has no serial number, else the device in any port.
    #[must_use]
    pub fn always_question(row: &Device, device: &str, only_port: bool) -> Self {
        let device = device.to_owned();
        Self::Page(Page::Devices(if only_port {
            devices::Page::AlwaysOnlyPort {
                device,
                port: row.port.clone(),
            }
        } else if row.scope == Scope::AnyOfModel {
            devices::Page::AlwaysAnyOfModel { device }
        } else {
            devices::Page::AlwaysAnyPort { device }
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::daemon::{DeviceHandle, DeviceTarget, RuleId};
    use crate::devices::Kind;
    use crate::rule::Target;
    use crate::text::Text;

    fn device(name: &str, vendor: &str, product: &str, id: &str) -> Device {
        Device {
            handle: DeviceHandle(1),
            name: name.into(),
            vendor: vendor.into(),
            product: product.into(),
            id: id.into(),
            kinds: vec![Kind::Other],
            port: "1-2".into(),
            state: DeviceTarget::Block,
            scope: Scope::AnyOfModel,
            input: false,
            unreadable: false,
            link: Link::Computer,
        }
    }

    fn rule(name: &str, vendor: &str, product: &str, id: &str, reach: Reach) -> Rule {
        Rule {
            id: RuleId(1),
            text: "allow".into(),
            raw: "allow".into(),
            target: Some(Target::Allow),
            name: name.into(),
            vendor: vendor.into(),
            product: product.into(),
            device_id: id.into(),
            reach,
            port: String::new(),
            kinds: vec![],
            conditional: false,
            comment: String::new(),
            problem: String::new(),
        }
    }

    fn candidate(row: Device) -> Candidate {
        Candidate {
            row,
            external: false,
            storage: false,
            required: false,
            rule: String::new(),
        }
    }

    fn own(text: &str) -> RowText {
        RowText::Own(text.into())
    }

    fn fixed(fixed: Fixed) -> RowText {
        RowText::Words(Message::Fixed(fixed))
    }

    #[test]
    fn the_maker_is_the_vendor_and_the_product_that_are_known() {
        assert_eq!(
            device("", "Logitech, Inc.", "Unifying Receiver", "").maker(),
            "Logitech, Inc. Unifying Receiver"
        );
        assert_eq!(
            device("", "Logitech, Inc.", "", "").maker(),
            "Logitech, Inc."
        );
        assert_eq!(
            device("", "", "Unifying Receiver", "").maker(),
            "Unifying Receiver"
        );
        assert_eq!(device("Mouse", "", "", "046d:c52b").maker(), "");
        assert_eq!(
            rule("", "Acme", "Stick", "", Reach::AnyOfModel).maker(),
            "Acme Stick"
        );
        assert_eq!(rule("", "", "", "1234:*", Reach::Narrowed).maker(), "");
        assert_eq!(
            candidate(device("", "Acme", "", "")).maker(),
            "Acme",
            "a device of the first run's list says its row's"
        );
    }

    #[test]
    fn a_device_is_headed_by_its_name_else_its_id_else_the_words_for_none() {
        assert_eq!(
            RowText::device_title(&device("Mouse", "", "", "046d:c52b")),
            own("Mouse")
        );
        assert_eq!(
            RowText::device_title(&device("", "Acme", "Stick", "046d:c52b")),
            own("046d:c52b")
        );
        assert_eq!(
            RowText::device_title(&device("", "Acme", "Stick", "")),
            fixed(Fixed::Devices(devices::Fixed::UnnamedDevice))
        );
        let mut unreadable = device("block id 1 odd", "", "", "");
        unreadable.unreadable = true;
        assert_eq!(
            RowText::device_title(&unreadable),
            fixed(Fixed::Devices(devices::Fixed::UnreadableDevice)),
            "the daemon's text is not its name"
        );
    }

    #[test]
    fn a_devices_maker_line_has_its_id_or_is_the_id_alone() {
        let known = device("Mouse", "Acme", "Stick", "046d:c52b");
        assert_eq!(
            RowText::device_maker(&known),
            RowText::Words(Message::Page(Page::Devices(devices::Page::MakerAndId {
                maker: "Acme Stick".into(),
                id: "046d:c52b".into(),
            })))
        );
        let unknown = device("Mouse", "", "", "046d:c52b");
        assert_eq!(RowText::device_maker(&unknown), own("046d:c52b"));
        let mut unreadable = device("block id 1 odd", "Acme", "", "046d:c52b");
        unreadable.unreadable = true;
        assert_eq!(
            RowText::device_maker(&unreadable),
            own("block id 1 odd"),
            "a device this app cannot read shows the daemon's text"
        );
    }

    #[test]
    fn a_rule_is_headed_by_what_it_is_about_in_its_pages_words() {
        let named = rule("Keyboard", "", "", "046d:c31c", Reach::ThisUnit);
        let by_id = rule("", "", "", "046d:c31c", Reach::AnyOfModel);
        let every = rule("", "", "", "", Reach::EveryDevice);
        let narrowed = rule("", "", "", "", Reach::Narrowed);
        for page in [RulePage::Rules, RulePage::Preset] {
            assert_eq!(RowText::rule_title(&named, page), own("Keyboard"));
            assert_eq!(RowText::rule_title(&by_id, page), own("046d:c31c"));
        }
        assert_eq!(
            RowText::rule_title(&every, RulePage::Rules),
            fixed(Fixed::Devices(devices::Fixed::EveryDevice))
        );
        assert_eq!(
            RowText::rule_title(&every, RulePage::Preset),
            fixed(Fixed::Presets(presets::Fixed::EveryDevice))
        );
        assert_eq!(
            RowText::rule_title(&narrowed, RulePage::Rules),
            fixed(Fixed::Devices(devices::Fixed::MatchingDevices))
        );
        assert_eq!(
            RowText::rule_title(&narrowed, RulePage::Preset),
            fixed(Fixed::Presets(presets::Fixed::MatchingDevices))
        );
        let mut unreadable = rule("", "", "", "", Reach::Unknown);
        unreadable.target = None;
        assert_eq!(
            RowText::rule_title(&unreadable, RulePage::Rules),
            fixed(Fixed::Devices(devices::Fixed::RuleNotUnderstood))
        );
    }

    #[test]
    fn a_rules_maker_line_is_its_maker_and_id_else_its_id() {
        let known = rule("", "Acme", "Stick", "046d:c31c", Reach::AnyOfModel);
        assert_eq!(
            RowText::rule_maker(&known, RulePage::Rules),
            RowText::Words(Message::Page(Page::Devices(devices::Page::MakerAndId {
                maker: "Acme Stick".into(),
                id: "046d:c31c".into(),
            })))
        );
        assert_eq!(
            RowText::rule_maker(&known, RulePage::Preset),
            RowText::Words(Message::Page(Page::Presets(presets::Page::Maker {
                maker: "Acme Stick".into(),
                id: "046d:c31c".into(),
            })))
        );
        let vendor_only = rule("", "", "", "046d:*", Reach::Narrowed);
        assert_eq!(
            RowText::rule_maker(&vendor_only, RulePage::Rules),
            own("046d:*")
        );
        let nothing = rule("", "", "", "", Reach::EveryDevice);
        assert_eq!(RowText::rule_maker(&nothing, RulePage::Preset), own(""));
    }

    fn english(message: &Message) -> String {
        Text::english().show(message).text
    }

    #[test]
    fn a_rules_row_says_what_it_does_or_why_it_cannot_be_read() {
        let model = rule("", "", "", "046d:c31c", Reach::AnyOfModel);
        assert_eq!(
            RowText::rule_decision(&model).shown(english),
            "Allow any device of this model"
        );
        let mut every = rule("", "", "", "", Reach::EveryDevice);
        every.target = Some(Target::Block);
        assert_eq!(
            RowText::rule_decision(&every).shown(english),
            "Block every device"
        );
        let mut unreadable = rule("", "", "", "", Reach::Unknown);
        unreadable.target = None;
        unreadable.problem = "unknown attribute".into();
        assert_eq!(
            RowText::rule_decision(&unreadable),
            own("unknown attribute"),
            "the parser's words, as they are"
        );
    }

    #[test]
    fn a_devices_row_says_its_maker_its_kinds_how_it_is_connected_and_its_port_in_one_line() {
        let mut row = device("Keyboard", "", "", "046d:c31c");
        row.kinds = vec![Kind::Keyboard, Kind::Storage];
        row.link = Link::Hub("Dock".into());
        assert_eq!(
            english(&Message::device_details(&row)),
            "046d:c31c · Keyboard, also Storage · Behind hub “Dock” · Port 1-2"
        );
        row.vendor = "Acme".into();
        row.link = Link::Unknown;
        row.port.clear();
        assert_eq!(
            english(&Message::device_details(&row)),
            "Acme (046d:c31c) · Keyboard, also Storage"
        );
        row.kinds.clear();
        row.vendor.clear();
        row.id.clear();
        assert_eq!(english(&Message::device_details(&row)), "Other device");
    }

    #[test]
    fn a_first_run_device_says_its_kind_and_its_port_in_one_line() {
        let mut row = device("Keyboard", "", "", "046d:c31c");
        row.kinds = vec![Kind::Keyboard, Kind::Storage];
        assert_eq!(
            english(&Message::candidate_details(&candidate(row.clone()))),
            "Keyboard · Port 1-2"
        );
        row.kinds.clear();
        row.port.clear();
        assert_eq!(
            english(&Message::candidate_details(&candidate(row))),
            "Other device"
        );
    }

    #[test]
    fn a_rules_row_lists_its_facts_in_one_line_or_none() {
        let mut row = rule("Keyboard", "", "", "", Reach::ThisUnit);
        assert_eq!(Message::rule_details(&row), None, "nothing to say");
        row.vendor = "Acme".into();
        row.device_id = "046d:c31c".into();
        row.port = "1-2".into();
        assert_eq!(
            Message::rule_details(&row).as_ref().map(english).as_deref(),
            Some("Acme (046d:c31c) · Port 1-2")
        );
        row.kinds = vec![Kind::Keyboard, Kind::Storage];
        row.conditional = true;
        row.comment = "the dock".into();
        assert_eq!(
            Message::rule_details(&row).as_ref().map(english).as_deref(),
            Some(
                "Acme (046d:c31c) · Port 1-2 · Keyboard, Storage · Only under a condition · the dock"
            )
        );
        let mut comment = rule("", "", "", "", Reach::EveryDevice);
        comment.comment = "mine".into();
        assert_eq!(
            Message::rule_details(&comment)
                .as_ref()
                .map(english)
                .as_deref(),
            Some("mine")
        );
    }

    #[test]
    fn a_presets_rule_says_what_it_does_and_its_facts_in_one_line_or_none() {
        let mut row = rule("Keyboard", "", "", "046d:c31c", Reach::ThisUnit);
        assert_eq!(
            english(&Message::preset_rule_decision(&row)),
            english(&Message::Page(Page::Devices(devices::Page::RuleDecision {
                target: row.target,
                reach: row.reach,
            }))),
            "as the Rules page says it"
        );
        assert_eq!(
            Message::preset_rule_details(&row, false),
            None,
            "nothing to say"
        );
        let details = |row: &Rule, disabled| {
            Message::preset_rule_details(row, disabled)
                .as_ref()
                .map(english)
        };
        row.comment = "desk".into();
        assert_eq!(details(&row, false).as_deref(), Some("desk"));
        row.port = "1-2".into();
        row.kinds = vec![Kind::Keyboard, Kind::Storage];
        row.conditional = true;
        assert_eq!(
            details(&row, true).as_deref(),
            Some(
                "Disabled, not applied · Port 1-2 · Keyboard, Storage · Only under a condition · desk"
            )
        );
        // a rule that could not be read says so, and nothing of its devices
        let mut unreadable = rule("", "", "", "", Reach::Unknown);
        unreadable.target = None;
        assert_eq!(
            english(&Message::preset_rule_decision(&unreadable)),
            english(&Message::rule_target(None))
        );
    }

    #[test]
    fn an_activity_entry_says_its_port_and_its_time_in_one_line() {
        assert_eq!(
            english(&Message::activity_details("1-2", "today 10:00")),
            "Port 1-2 · today 10:00"
        );
        assert_eq!(
            english(&Message::activity_details("", "today 10:00")),
            "today 10:00"
        );
        assert_eq!(english(&Message::activity_details("1-2", "")), "Port 1-2");
        assert_eq!(english(&Message::activity_details("", "")), "");
    }

    #[test]
    fn allow_always_asks_of_the_port_else_the_model_else_any_port() {
        let mut row = device("Mouse", "", "", "046d:c52b");
        assert_eq!(
            english(&Message::always_question(&row, "Mouse", false)),
            "“Mouse” has no serial number, so the rule allows any device of this model, in any port."
        );
        assert_eq!(
            english(&Message::always_question(&row, "Mouse", true)),
            "The rule allows “Mouse” only in port 1-2.",
            "the port narrows it whatever the device is"
        );
        row.scope = Scope::ThisUnit;
        assert_eq!(
            english(&Message::always_question(&row, "Mouse", false)),
            "The rule allows “Mouse” in any port."
        );
        assert_eq!(
            english(&Message::always_question(&row, "Mouse", true)),
            "The rule allows “Mouse” only in port 1-2."
        );
    }

    #[test]
    fn a_devices_row_offers_what_its_state_and_its_description_allow() {
        let mut row = device("Mouse", "", "", "046d:c52b");
        let offer = row.offer(false);
        assert!(offer.allow && offer.block && offer.allow_always && offer.any_of_model);
        row.state = DeviceTarget::Allow;
        assert!(!row.offer(false).allow);
        row.scope = Scope::ThisUnit;
        assert!(!row.offer(false).any_of_model);
        row.unreadable = true;
        assert!(!row.offer(false).always_offered);
        assert!(!row.offer(true).block);
    }

    #[test]
    fn a_device_of_the_first_runs_list_is_headed_and_says_its_maker() {
        let known = candidate(device("Mouse", "Acme", "Stick", "046d:c52b"));
        assert_eq!(RowText::candidate_title(&known), own("Mouse"));
        assert_eq!(
            RowText::candidate_maker(&known),
            RowText::Words(Message::Page(Page::Guide(guide::Page::Maker {
                maker: "Acme Stick".into(),
                id: "046d:c52b".into(),
            })))
        );
        let bare = candidate(device("", "", "", ""));
        assert_eq!(
            RowText::candidate_title(&bare),
            fixed(Fixed::Guide(guide::Fixed::UnnamedDevice))
        );
        assert_eq!(RowText::candidate_maker(&bare), own(""));
        let by_id = candidate(device("", "", "", "046d:c52b"));
        assert_eq!(RowText::candidate_title(&by_id), own("046d:c52b"));
        assert_eq!(RowText::candidate_maker(&by_id), own("046d:c52b"));
    }

    #[test]
    fn a_sentence_names_a_device_or_a_rule_by_its_label_else_in_words() {
        assert_eq!(RowText::device_in_sentence("Mouse"), own("Mouse"));
        assert_eq!(
            RowText::device_in_sentence(""),
            RowText::Words(Message::DeviceWithoutName)
        );
        for page in [RulePage::Rules, RulePage::Preset] {
            assert_eq!(RowText::rule_in_sentence("Keyboard", page), own("Keyboard"));
        }
        assert_eq!(
            RowText::rule_in_sentence("", RulePage::Rules),
            fixed(Fixed::Devices(devices::Fixed::ThisRule))
        );
        assert_eq!(
            RowText::rule_in_sentence("", RulePage::Preset),
            fixed(Fixed::Presets(presets::Fixed::ThisRule))
        );
        assert_eq!(RowText::rule_in_outcome("046d:c31c"), own("046d:c31c"));
        assert_eq!(
            RowText::rule_in_outcome(""),
            RowText::Words(Message::RuleWithoutName)
        );
    }

    #[test]
    fn an_activity_entry_is_headed_by_its_device_else_the_words_for_none() {
        let mut entry = Entry {
            time: 0,
            device: "Mouse".into(),
            port: String::new(),
            event: crate::activity::Event::Block,
        };
        assert_eq!(RowText::activity_title(&entry), own("Mouse"));
        entry.device.clear();
        assert_eq!(
            RowText::activity_title(&entry),
            fixed(Fixed::Devices(devices::Fixed::UnnamedDevice))
        );
    }

    #[test]
    fn a_rules_accessible_name_is_built_from_its_row() {
        let mut every = rule("", "", "", "", Reach::EveryDevice);
        every.target = Some(Target::Block);
        assert_eq!(
            english(&Message::rule_accessible(&every, 2)),
            "Rule 2, Every device, Block every device"
        );
        let mut unreadable = rule("", "", "", "", Reach::EveryDevice);
        unreadable.target = None;
        unreadable.problem = "unknown keyword".into();
        assert_eq!(
            english(&Message::rule_accessible(&unreadable, 1)),
            "Rule 1, Rule not understood, unknown keyword"
        );
        let named = rule("Stick", "", "", "", Reach::ThisUnit);
        assert_eq!(
            english(&Message::preset_rule_accessible(&named, 3, false)),
            "Rule 3, Stick, Allow this device only"
        );
        assert_eq!(
            english(&Message::preset_rule_accessible(&named, 3, true)),
            "Rule 3, Stick, Allow this device only, disabled"
        );
    }

    #[test]
    fn a_devices_accessible_name_is_built_from_its_row() {
        let mut stick = device("Stick", "", "", "");
        let named = english(&Message::device_accessible(&stick));
        assert!(named.starts_with("Stick, "), "{named}");
        assert!(named.ends_with(", port 1-2, Blocked"), "{named}");
        assert!(named.contains("Plugged into the computer"), "{named}");
        stick.link = Link::Unknown;
        stick.name.clear();
        let bare = english(&Message::device_accessible(&stick));
        assert!(bare.starts_with("Unnamed device, "), "{bare}");
        assert!(!bare.contains("computer"), "{bare}");
    }

    #[test]
    fn a_first_run_devices_accessible_name_says_what_is_called_out_only_when_there_is_something() {
        let mut stick = candidate(device("Stick", "", "", ""));
        assert_eq!(
            english(&Message::candidate_accessible(&stick)),
            "Stick, Other device, port 1-2"
        );
        stick.storage = true;
        let called = english(&Message::candidate_accessible(&stick));
        assert!(
            called.starts_with("Stick, Other device, port 1-2, "),
            "{called}"
        );
    }

    #[test]
    fn an_activity_entry_s_accessible_name_is_built_from_the_entry() {
        let mut entry = Entry {
            time: 0,
            device: String::new(),
            port: "1-2".into(),
            event: crate::activity::Event::Block,
        };
        let named = english(&Message::activity_accessible(&entry, "10:00"));
        assert!(named.starts_with("Unnamed device, "), "{named}");
        assert!(named.ends_with(", Port 1-2 · 10:00"), "{named}");
        entry.port.clear();
        let unplaced = english(&Message::activity_accessible(&entry, "10:00"));
        assert!(unplaced.ends_with(", 10:00"), "{unplaced}");
    }

    #[test]
    fn a_line_is_shown_as_it_is_or_through_the_frontends_form() {
        assert_eq!(own("Mouse").shown(|_| "words".into()), "Mouse");
        assert_eq!(
            fixed(Fixed::Devices(devices::Fixed::UnnamedDevice)).shown(|_| "words".into()),
            "words"
        );
    }
}
