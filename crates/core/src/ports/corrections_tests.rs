use super::fixture::Tree;
use super::*;
use crate::store::{File, Problem};

fn map_of(name: &str) -> Map {
    scan(Tree::load(name).root()).expect("scans")
}

fn id(chain: &str) -> PortId {
    PortId(format!("pci0000:00/14.0#{chain}"))
}

fn chains(outline: &Outline, side: Side) -> Vec<String> {
    outline
        .sides
        .iter()
        .find(|(s, _)| *s == side)
        .expect("every side")
        .1
        .iter()
        .map(|e| {
            e.port
                .id
                .as_str()
                .rsplit('#')
                .next()
                .expect("a chain")
                .to_owned()
        })
        .collect()
}

fn outline(map: &Map, layouts: &Layouts) -> Outline {
    Outline::new(map, &[], layouts.current())
}

#[test]
fn moving_a_port_from_one_side_to_another_moves_it_on_the_outline() {
    let map = map_of("laptop");
    let mut layouts = Layouts::default();
    assert_eq!(chains(&outline(&map, &layouts), Side::Left), ["1", "2"]);
    layouts
        .current_mut()
        .correct(&id("2"), |c| c.side = Some(Side::Right));
    let moved = outline(&map, &layouts);
    assert_eq!(chains(&moved, Side::Left), ["1"]);
    assert_eq!(chains(&moved, Side::Right), ["2"]);
    let entry = &moved
        .sides
        .iter()
        .find(|(s, _)| *s == Side::Right)
        .expect("right")
        .1[0];
    assert_eq!(entry.firmware_side, Some(Side::Left));
    assert_eq!(entry.correction.side, Some(Side::Right));
}

#[test]
fn a_port_the_firmware_does_not_place_goes_on_the_side_the_user_gives() {
    let map = map_of("vm");
    let mut layouts = Layouts::default();
    let first = map.ports()[0].id.clone();
    layouts
        .current_mut()
        .correct(&first, |c| c.side = Some(Side::Back));
    let placed = Outline::new(&map, &[], layouts.current());
    assert!(placed.placed());
    assert_eq!(placed.unplaced.len(), 14);
}

#[test]
fn the_order_along_a_side_follows_the_user() {
    let map = map_of("laptop");
    let mut layouts = Layouts::default();
    let before = outline(&map, &layouts);
    assert!(layouts.move_along(&before, &id("2"), -1));
    assert_eq!(chains(&outline(&map, &layouts), Side::Left), ["2", "1"]);
    // already first
    assert!(!layouts.move_along(&outline(&map, &layouts), &id("2"), -1));
    assert!(layouts.move_along(&outline(&map, &layouts), &id("2"), 5));
    assert_eq!(chains(&outline(&map, &layouts), Side::Left), ["1", "2"]);
    // a port on no side does not move
    assert!(!layouts.move_along(&outline(&map, &layouts), &id("3"), 1));
}

#[test]
fn a_hidden_port_leaves_the_outline_and_stays_in_the_tree() {
    let map = map_of("laptop");
    let mut layouts = Layouts::default();
    layouts.current_mut().correct(&id("1"), |c| c.hidden = true);
    let shown = outline(&map, &layouts);
    assert_eq!(chains(&shown, Side::Left), ["2"]);
    assert_eq!(shown.hidden, 1);
    assert!(shown.tree.iter().any(|l| matches!(
        l,
        Line::Port { entry, .. } if entry.port.id == id("1") && entry.correction.hidden
    )));
}

#[test]
fn reset_gives_back_the_firmwares_outline() {
    let map = map_of("laptop");
    let firmware = outline(&map, &Layouts::default());
    let mut layouts = Layouts::default();
    layouts.current_mut().correct(&id("1"), |c| {
        c.side = Some(Side::Front);
        c.name = "left USB-C".into();
    });
    layouts.current_mut().correct(&id("2"), |c| c.hidden = true);
    layouts.reset(&id("2"));
    assert_eq!(layouts.current().map(|l| l.ports.len()), Some(1));
    layouts.reset_all();
    assert_eq!(outline(&map, &layouts), firmware);
}

#[test]
fn a_correction_that_changes_nothing_is_not_kept_and_a_name_is_made_safe() {
    let mut layouts = Layouts::default();
    layouts
        .current_mut()
        .correct(&id("1"), |c| c.name = "Left\u{202e} port\n".into());
    assert_eq!(
        layouts
            .current()
            .and_then(|l| l.get(&id("1")))
            .map(|c| c.name.as_str()),
        Some("Left port")
    );
    layouts.current_mut().correct(&id("1"), |c| c.name.clear());
    assert_eq!(layouts.current().map(|l| l.ports.len()), Some(0));
}

#[test]
fn corrections_hold_when_the_buses_are_numbered_differently() {
    let mut layouts = Layouts::default();
    layouts.current_mut().correct(&id("1.3"), |c| {
        c.side = Some(Side::Right);
        c.name = "dock USB-C".into();
    });
    for tree in ["dock", "dock-renumbered"] {
        let shown = outline(&map_of(tree), &layouts);
        let right = &shown
            .sides
            .iter()
            .find(|(s, _)| *s == Side::Right)
            .expect("right")
            .1;
        assert_eq!(right.len(), 1, "{tree}");
        assert_eq!(right[0].correction.name, "dock USB-C");
    }
}

#[test]
fn corrections_are_saved_and_read_back() {
    let dir = std::env::temp_dir().join(format!("usbguard-gui-ports-{}", std::process::id()));
    let path = dir.join("ports.toml");
    let mut file = File::<Layouts>::open(Some(path.clone()));
    file.update(|l| {
        l.current_mut().correct(&id("2"), |c| {
            c.side = Some(Side::Back);
            c.order = Some(0);
            c.name = "back".into();
            c.hidden = false;
        });
    })
    .expect("saves");
    let text = std::fs::read_to_string(&path).expect("written");
    assert!(text.contains("side = \"back\""), "{text}");
    assert!(!text.contains("hidden"), "{text}");
    let again = File::<Layouts>::open(Some(path));
    assert_eq!(again.value(), file.value());
    assert_eq!(again.problem(), None::<&Problem>);
    std::fs::remove_dir_all(&dir).expect("removes");
}

#[test]
fn layouts_are_made_renamed_copied_switched_and_removed() {
    let map = map_of("laptop");
    let mut layouts = Layouts::default();
    assert_eq!(layouts.to_json(), r#"{"active":-1,"names":[]}"#);
    assert_eq!(layouts.add("Laptop alone", false), 0);
    layouts
        .current_mut()
        .correct(&id("2"), |c| c.side = Some(Side::Right));
    // a copy keeps the corrections, then goes its own way
    assert_eq!(layouts.add("Laptop + dock", true), 1);
    assert_eq!(chains(&outline(&map, &layouts), Side::Right), ["2"]);
    layouts.reset(&id("2"));
    assert_eq!(
        chains(&outline(&map, &layouts), Side::Right),
        Vec::<String>::new()
    );
    assert!(layouts.switch(0));
    assert_eq!(chains(&outline(&map, &layouts), Side::Right), ["2"]);
    assert!(!layouts.switch(5));
    // names stay apart
    assert_eq!(layouts.add("Laptop alone", false), 2);
    assert_eq!(
        layouts.names().collect::<Vec<_>>(),
        ["Laptop alone", "Laptop + dock", "Laptop alone 2"]
    );
    assert!(layouts.rename(2, "Desk"));
    assert!(layouts.rename(1, ""));
    assert_eq!(
        layouts.names().collect::<Vec<_>>(),
        ["Laptop alone", "Laptop + dock", "Desk"]
    );
    assert_eq!(
        layouts.to_json(),
        r#"{"active":2,"names":["Laptop alone","Laptop + dock","Desk"]}"#
    );
}

#[test]
fn removing_a_layout_keeps_the_active_one_or_takes_the_one_before() {
    let mut layouts = Layouts::default();
    for name in ["A", "B", "C"] {
        layouts.add(name, false);
    }
    layouts.switch(2);
    assert!(layouts.remove(0));
    assert_eq!(layouts.current().map(|l| l.name.as_str()), Some("C"));
    assert!(layouts.remove(1));
    assert_eq!(layouts.current().map(|l| l.name.as_str()), Some("B"));
    assert!(layouts.remove(0));
    assert_eq!(layouts.current(), None);
    assert!(!layouts.remove(0));
    // with none left the outline is the firmware's
    let map = map_of("laptop");
    assert_eq!(outline(&map, &layouts), Outline::new(&map, &[], None));
}
