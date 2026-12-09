//! What each port's dialog says of the active preset and of the policy's rules.

use usbguard_gui_core::daemon::{RuleId, RuleLine};
use usbguard_gui_core::devices::UsbIds;
use usbguard_gui_core::ports::templates::{self, Shape, Template};
use usbguard_gui_core::ports::{
    ConnectType, Correction, Entry, Half, Line, Outline, Port, PortId, Status,
};
use usbguard_gui_core::rule::{Document, parse_rule};
use usbguard_gui_core::rules_view;

use super::{PortsView, TemplatePreset, details};

/// An empty socket named `id`, whose kernel names are `via`.
pub fn entry(id: &str, via: &[&str]) -> Entry {
    let halves = via
        .iter()
        .enumerate()
        .map(|(at, via)| Half {
            via_port: (*via).to_owned(),
            super_speed: at == 1,
            device: None,
        })
        .collect();
    Entry {
        port: Port {
            id: PortId::from_string(id.to_owned()),
            controller: "pci0000:00/14.0".to_owned(),
            connect_type: ConnectType::Hotplug,
            location: None,
            halves,
            parent: None,
            behind_removable_hub: false,
        },
        status: Status::Empty,
        devices: Vec::new(),
        correction: Correction::default(),
        firmware_side: None,
    }
}

/// Two sockets the outline cannot place: `a` with both halves and `b` with one.
fn outline() -> Outline {
    let (a, b) = (entry("a", &["1-1", "2-1"]), entry("b", &["1-2"]));
    Outline {
        unplaced: vec![a.clone(), b.clone()],
        tree: vec![
            Line::Controller("pci0000:00/14.0".to_owned()),
            Line::Port { depth: 1, entry: a },
            Line::Port { depth: 1, entry: b },
        ],
        ..Outline::default()
    }
}

fn listed(rules: &[&str]) -> Vec<rules_view::Row> {
    let lines: Vec<RuleLine> = (1..)
        .zip(rules)
        .map(|(id, text)| RuleLine {
            id: RuleId(id),
            text: (*text).to_owned(),
            rule: parse_rule(text),
        })
        .collect();
    rules_view::rows(&lines, &UsbIds::default())
}

/// A preset named Desk that blocks everything in the port `a`.
fn desk() -> TemplatePreset {
    let id = PortId::from_string("a".to_owned());
    let via = ["1-1".to_owned(), "2-1".to_owned()];
    let rules = templates::rules(&Template::BlockAll, &id, &via);
    TemplatePreset {
        name: "Desk".to_owned(),
        document: templates::write(&Document::default(), &id, rules),
    }
}

fn view(preset: Option<&TemplatePreset>, rules: &[rules_view::Row]) -> PortsView {
    let outline = outline();
    PortsView {
        details: details(&outline, preset, rules),
        preset: preset.map(|preset| preset.name.clone()),
        outline,
        ..PortsView::default()
    }
}

fn port(id: &str) -> PortId {
    PortId::from_string(id.to_owned())
}

#[test]
fn a_port_has_the_template_the_active_preset_holds_for_it() {
    let desk = desk();
    let view = view(Some(&desk), &[]);
    assert_eq!(view.details.len(), 2, "one for each port of the tree");
    let applied = view.template(&port("a")).expect("the port's template");
    assert_eq!(applied.template, Shape::Block);
    assert!(!applied.stale);
    assert_eq!(view.template(&port("b")), None);
    assert_eq!(view.preset.as_deref(), Some("Desk"));
}

#[test]
fn without_an_active_preset_no_port_has_a_template() {
    let view = view(None, &[]);
    assert_eq!(view.preset, None);
    assert_eq!(view.template(&port("a")), None);
    assert_eq!(view.details.len(), 2);
}

#[test]
fn a_port_lists_the_rules_that_name_one_of_its_kernel_names() {
    let rules = listed(&[
        "allow id 046d:c31c",
        "block via-port \"2-1\"",
        "allow id 0781:5567 via-port \"1-2\"",
        "block via-port \"1-10\"",
    ]);
    let view = view(None, &rules);
    let texts = |id: &str| -> Vec<&str> {
        view.rules(&port(id))
            .iter()
            .map(|row| row.raw.as_str())
            .collect()
    };
    assert_eq!(texts("a"), ["block via-port \"2-1\""]);
    assert_eq!(texts("b"), ["allow id 0781:5567 via-port \"1-2\""]);
}

#[test]
fn a_port_the_outline_does_not_have_says_nothing() {
    let view = view(Some(&desk()), &listed(&["block via-port \"1-1\""]));
    assert_eq!(view.detail(&port("gone")), None);
    assert_eq!(view.template(&port("gone")), None);
    assert_eq!(view.rules(&port("gone")), []);
}

#[test]
fn a_ports_dialog_offers_what_its_template_and_the_waiting_allow() {
    use usbguard_gui_core::ports::dialog::TemplateView;
    let desk = desk();
    let view = view(Some(&desk), &[]);
    let TemplateView::Preset(with) = view.template_view(&port("a"), true) else {
        panic!("a preset is active")
    };
    assert!(with.remove.enabled, "port a has a template");
    let TemplateView::Preset(without) = view.template_view(&port("b"), true) else {
        panic!("a preset is active")
    };
    assert!(!without.remove.enabled, "port b has none");
    let TemplateView::Preset(waiting) = view.template_view(&port("a"), false) else {
        panic!("a preset is active")
    };
    assert!(!waiting.block.enabled && !waiting.remove.enabled);
    assert!(matches!(
        super::PortsView::default().template_view(&port("a"), true),
        TemplateView::NoPreset { .. }
    ));
}
