use super::*;
use crate::ports::Layout;
use crate::ports::templates::{Applied, Shape};
use crate::text::Text;

fn said(message: &Message) -> String {
    Text::english().show(message).text
}

fn applied(stale: bool) -> Applied {
    Applied {
        template: Shape::Block,
        kind: None,
        devices: 0,
        stale,
    }
}

fn layouts(names: &[&str], active: usize) -> Layouts {
    Layouts {
        active,
        layouts: names
            .iter()
            .map(|name| Layout {
                name: (*name).to_owned(),
                ..Layout::default()
            })
            .collect(),
        ..Layouts::default()
    }
}

#[test]
fn the_side_list_starts_with_the_firmwares_and_maps_back() {
    let choices = SideChoices::new(Some(Side::Back));
    let labels: Vec<String> = choices.labels().iter().map(said).collect();
    assert_eq!(labels.len(), 1 + Side::ALL.len());
    assert!(labels[0].contains("Back"), "{labels:?}");
    assert_eq!(
        said(&SideChoices::new(None).labels()[0]),
        "As the firmware says (none)"
    );
    for side in Side::ALL {
        assert_eq!(
            SideChoices::side_at(SideChoices::index_of(Some(side))),
            Some(side)
        );
    }
    assert_eq!(SideChoices::index_of(None), 0);
    assert_eq!(SideChoices::side_at(0), None, "the firmware's side");
    assert_eq!(SideChoices::side_at(99), None, "past the list");
}

#[test]
fn the_move_buttons_follow_the_side_the_port_is_drawn_on() {
    for (side, along, earlier) in [
        (Side::Back, Along::Across, "Move left"),
        (Side::Front, Along::Across, "Move left"),
        (Side::Left, Along::Down, "Move up"),
        (Side::Right, Along::Down, "Move up"),
    ] {
        let moves = Moves::of(Some(side));
        assert_eq!(moves.along, along, "{side:?}");
        assert_eq!(said(&moves.earlier), earlier);
        assert!(moves.enabled);
    }
    let across = Moves::of(Some(Side::Back));
    assert_eq!(said(&across.later), "Move right");
    let none = Moves::of(None);
    assert_eq!(said(&none.later), "Move down");
    assert!(!none.enabled, "nothing to move along without a side");
}

#[test]
fn without_an_active_preset_the_dialog_sends_the_user_to_the_presets() {
    let TemplateView::NoPreset { sentence, go } = TemplateView::of(None, None, true) else {
        panic!("no preset")
    };
    assert!(said(&sentence).contains("there is none"));
    assert_eq!(said(&go), "Go to presets");
}

fn offer(view: TemplateView) -> TemplateOffer {
    match view {
        TemplateView::Preset(offer) => *offer,
        TemplateView::NoPreset { .. } => panic!("a preset"),
    }
}

#[test]
fn a_port_with_no_template_cannot_remove_one() {
    let offer = offer(TemplateView::of(Some("Home"), None, true));
    assert!(said(&offer.sentence).starts_with("No template"));
    assert!(offer.stale.is_none());
    assert!(offer.block.enabled && offer.devices.enabled && offer.kind.enabled);
    assert!(!offer.remove.enabled);
    assert!(said(&offer.written_first).contains("Home"));
}

#[test]
fn a_template_that_no_longer_matches_offers_to_regenerate() {
    let fine = offer(TemplateView::of(Some("Home"), Some(&applied(false)), true));
    assert!(fine.stale.is_none());
    assert!(fine.remove.enabled);
    let old = offer(TemplateView::of(Some("Home"), Some(&applied(true)), true));
    let stale = old.stale.expect("a warning");
    assert!(said(&stale.warning).contains("no longer matches"));
    assert_eq!(said(&stale.regenerate.label), "Regenerate");
    assert!(stale.regenerate.enabled);
}

#[test]
fn while_a_template_waits_nothing_writes_another() {
    let busy = offer(TemplateView::of(Some("Home"), Some(&applied(true)), false));
    assert!(!busy.block.enabled && !busy.devices.enabled && !busy.kind.enabled);
    assert!(!busy.remove.enabled);
    assert!(!busy.stale.expect("a warning").regenerate.enabled);
}

#[test]
fn only_devices_i_list_needs_one_ticked() {
    assert!(!devices_usable(0));
    assert!(devices_usable(1));
}

#[test]
fn each_layout_dialog_says_its_own_words() {
    let two = layouts(&["Laptop", "Dock"], 1);
    let new = LayoutDialog::of(LayoutAsk::New, &two).expect("new");
    assert_eq!(said(&new.title), "New layout");
    assert_eq!(said(&new.button), "Create");
    assert_eq!(new.first_name, "");
    assert_eq!(new.renames, None);

    let copy = LayoutDialog::of(LayoutAsk::Duplicate, &two).expect("duplicate");
    assert_eq!(said(&copy.title), "Duplicate layout");
    assert!(said(&copy.hint).contains("Dock"));
    assert_eq!(said(&copy.button), "Create");

    let rename = LayoutDialog::of(LayoutAsk::Rename, &two).expect("rename");
    assert_eq!(said(&rename.title), "Rename layout");
    assert_eq!(said(&rename.button), "Rename");
    assert_eq!(rename.first_name, "Dock");
    assert_eq!(rename.renames, Some(1));
}

#[test]
fn there_is_nothing_to_rename_without_a_layout() {
    let none = Layouts::default();
    assert!(LayoutDialog::of(LayoutAsk::Rename, &none).is_none());
    assert!(LayoutDialog::of(LayoutAsk::New, &none).is_some());
}
