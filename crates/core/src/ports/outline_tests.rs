use super::fixture::Tree;
use super::*;
use crate::daemon::{DeviceHandle, DeviceTarget};
use crate::devices::{Kind, Link, Row};
use crate::policy::Scope;

fn map_of(name: &str) -> Map {
    scan(Tree::load(name).root()).expect("scans")
}

fn row(handle: u32, name: &str, port: &str, state: DeviceTarget) -> Row {
    Row {
        handle: DeviceHandle(handle),
        name: name.into(),
        vendor: String::new(),
        product: String::new(),
        id: String::new(),
        kinds: vec![Kind::Mouse],
        port: port.into(),
        state,
        scope: Scope::ThisUnit,
        input: false,
        unreadable: false,
        link: Link::Computer,
    }
}

fn side(outline: &Outline, side: Side) -> &[Entry] {
    &outline
        .sides
        .iter()
        .find(|(s, _)| *s == side)
        .expect("every side")
        .1
}

fn chains(entries: &[Entry]) -> Vec<&str> {
    entries
        .iter()
        .map(|e| e.port.id.as_str().rsplit('#').next().expect("a chain"))
        .collect()
}

#[test]
fn a_machine_without_locations_puts_every_port_in_one_group_and_the_tree() {
    let outline = Outline::new(&map_of("vm"), &[], None);
    assert!(!outline.placed());
    assert_eq!(outline.unplaced.len(), 15);
    assert!(Side::ALL.iter().all(|s| side(&outline, *s).is_empty()));
    assert_eq!(outline.tree.len(), 16);
    assert_eq!(
        outline.tree[0],
        Line::Controller("pci0000:00/02.1/00.0".into())
    );
    assert!(
        outline.tree[1..]
            .iter()
            .all(|l| matches!(l, Line::Port { depth: 1, .. }))
    );
}

#[test]
fn a_device_the_daemon_does_not_list_shows_by_its_sysfs_name_without_a_state() {
    let outline = Outline::new(&map_of("vm"), &[], None);
    let tablet = &outline.unplaced[0];
    assert_eq!(tablet.status, Status::Unknown);
    assert_eq!(tablet.devices.len(), 1);
    assert_eq!(tablet.devices[0].label, "QEMU USB Tablet");
    assert_eq!(tablet.devices[0].handle, None);
    assert_eq!(outline.unplaced[1].status, Status::Empty);
}

#[test]
fn the_daemon_decides_a_devices_name_and_state_in_either_half() {
    let map = map_of("laptop");
    let rows = [
        row(1, "Mouse", "1-1", DeviceTarget::Allow),
        row(2, "Stick", "2-1", DeviceTarget::Block),
    ];
    let outline = Outline::new(&map, &rows, None);
    let left = side(&outline, Side::Left);
    assert_eq!(left[0].status, Status::Allowed);
    assert_eq!(left[0].devices[0].handle, Some(1));
    assert_eq!(left[0].devices[0].label, "Mouse");
    // the flash drive sits in the USB 3 half, 2-1, of the socket named by 1-2
    assert_eq!(left[1].port.via_ports().collect::<Vec<_>>(), ["1-2", "2-1"]);
    assert_eq!(left[1].status, Status::Blocked);
    assert_eq!(left[1].devices[0].state, Some(DeviceTarget::Block));
}

#[test]
fn sockets_go_on_their_side_in_order_and_internal_ports_only_in_the_tree() {
    let outline = Outline::new(&map_of("laptop"), &[], None);
    assert!(outline.placed());
    // upper before lower
    assert_eq!(chains(side(&outline, Side::Left)), ["1", "2"]);
    assert_eq!(side(&outline, Side::Right), []);
    // the two hard-wired ports are not drawn but are in the tree
    assert_eq!(outline.unplaced, []);
    let in_tree: Vec<&Entry> = outline
        .tree
        .iter()
        .filter_map(|l| match l {
            Line::Port { entry, .. } => Some(entry),
            Line::Controller(_) => None,
        })
        .collect();
    assert_eq!(in_tree.len(), 4);
    assert_eq!(in_tree.iter().filter(|e| !e.port.is_external()).count(), 2);
    assert!(
        in_tree
            .iter()
            .all(|e| e.usb3() == (e.port.halves.len() == 2))
    );
}

#[test]
fn a_docks_ports_are_in_their_own_group_and_sit_under_its_socket_in_the_tree() {
    let outline = Outline::new(&map_of("dock"), &[], None);
    assert_eq!(outline.docked.len(), 4);
    assert!(outline.docked.iter().all(|e| e.port.behind_removable_hub));
    assert!(
        outline
            .unplaced
            .iter()
            .all(|e| !e.port.behind_removable_hub)
    );
    assert!(Side::ALL.iter().all(|s| {
        side(&outline, *s)
            .iter()
            .all(|e| !e.port.behind_removable_hub)
    }));
    let depth_of = |chain: &str| {
        outline.tree.iter().find_map(|l| match l {
            Line::Port { depth, entry }
                if entry.port.id.as_str().ends_with(&format!("#{chain}")) =>
            {
                Some(*depth)
            }
            _ => None,
        })
    };
    assert_eq!(depth_of("1"), Some(1));
    assert_eq!(depth_of("1.3"), Some(2));
    // a dock is a hub in each half, two devices as the daemon lists them
    let socket = outline
        .tree
        .iter()
        .find_map(|l| match l {
            Line::Port { entry, .. } if entry.port.id.as_str().ends_with("#1") => Some(entry),
            _ => None,
        })
        .expect("the dock's socket");
    assert_eq!(socket.devices.len(), 2);
}

#[test]
fn every_group_is_there_and_an_unlisted_device_has_no_handle() {
    let outline = Outline::new(&map_of("vm"), &[], None);
    assert!(!outline.placed());
    assert_eq!(
        outline
            .sides
            .iter()
            .map(|(side, _)| *side)
            .collect::<Vec<_>>(),
        Side::ALL
    );
    assert!(outline.sides.iter().all(|(_, ports)| ports.is_empty()));
    let port = &outline.unplaced[0];
    assert_eq!(port.devices[0].handle, None);
    assert_eq!(port.status, Status::Unknown);
    assert_eq!(port.port.via_ports().next(), Some("1-1"));
    assert!(matches!(outline.tree[0], Line::Controller(_)));
    assert!(matches!(
        &outline.tree[1],
        Line::Port { entry, .. } if entry.port.id.as_str() == "pci0000:00/02.1/00.0#1"
    ));
}

#[test]
fn a_port_is_named_by_the_user_else_by_the_kernel_in_either_half() {
    let map = map_of("laptop");
    let plain = Outline::new(&map, &[], None);
    assert_eq!(plain.port_name("1-2").as_deref(), Some("1-2"));
    let id = side(&plain, Side::Left)[1].port.id.clone();
    let mut layout = Layout::default();
    layout.correct(&id, |c| c.name = "Left USB-C".to_owned());
    let named = Outline::new(&map, &[], Some(&layout));
    assert_eq!(named.port_name("1-2").as_deref(), Some("Left USB-C"));
    assert_eq!(named.port_name("2-1").as_deref(), Some("Left USB-C"));
    assert_eq!(named.port_name("9-9"), None);
}

#[test]
fn a_state_has_an_icon_and_an_unknown_one_a_question() {
    let plugged = |state| {
        Plugged {
            handle: None,
            label: String::new(),
            state,
            unreadable: false,
        }
        .icon()
    };
    assert_eq!(plugged(Some(DeviceTarget::Allow)), "emblem-success");
    assert_eq!(plugged(Some(DeviceTarget::Block)), "emblem-locked");
    assert_eq!(plugged(Some(DeviceTarget::Reject)), "emblem-locked");
    assert_eq!(plugged(None), "dialog-question");
    assert_eq!(Status::Allowed.icon(), "emblem-success");
    assert_eq!(Status::Blocked.icon(), "emblem-locked");
    assert_eq!(Status::Empty.icon(), "drive-removable-media-usb");
    assert_eq!(Status::Unknown.icon(), "dialog-question");
}

#[test]
fn a_port_is_found_by_its_id_among_all_of_them() {
    let outline = Outline::new(&map_of("vm"), &[], None);
    assert_eq!(outline.entries().count(), 15);
    let first = outline.entries().next().expect("a port").clone();
    assert_eq!(outline.entry(first.port.id.as_str()), Some(&first));
    assert_eq!(outline.entry("no such port"), None);
    assert!(!outline.corrected());
}

#[test]
fn a_port_is_drawn_where_the_user_put_it_unless_hidden() {
    let outline = Outline::new(&map_of("vm"), &[], None);
    let mut entry = outline.entries().next().expect("a port").clone();
    assert_eq!(entry.drawn_side(), entry.firmware_side);
    assert!(!entry.corrected());
    entry.correction.side = Some(Side::Back);
    assert_eq!(entry.drawn_side(), Some(Side::Back));
    assert!(entry.corrected());
    entry.correction.hidden = true;
    assert_eq!(entry.drawn_side(), None);
}

#[test]
fn the_back_and_the_front_run_across() {
    assert_eq!(Side::ALL.map(Side::across), [false, false, true, true]);
}

#[test]
fn a_device_in_a_port_offers_what_its_state_and_a_waiting_request_leave() {
    let plugged = |handle, state, unreadable| Plugged {
        handle,
        label: String::new(),
        state,
        unreadable,
    };
    // nothing can be asked for a device the daemon does not list
    assert_eq!(
        plugged(None, Some(DeviceTarget::Block), false).offer(false),
        None
    );
    let blocked = plugged(Some(7), Some(DeviceTarget::Block), false)
        .offer(false)
        .expect("a listed device");
    assert!(blocked.allow && blocked.block && blocked.always_offered && blocked.allow_always);
    // no Allow for one allowed already
    let allowed = plugged(Some(7), Some(DeviceTarget::Allow), false)
        .offer(false)
        .expect("a listed device");
    assert!(!allowed.allow && allowed.block && allowed.allow_always);
    // a device request that waits for its password prompt turns all three off
    let waiting = plugged(Some(7), Some(DeviceTarget::Block), false)
        .offer(true)
        .expect("a listed device");
    assert!(!waiting.allow && !waiting.block && !waiting.allow_always);
    assert!(waiting.always_offered, "still on the row");
    // no rule can be written for a device this app cannot read
    let unreadable = plugged(Some(7), Some(DeviceTarget::Block), true)
        .offer(false)
        .expect("a listed device");
    assert!(unreadable.allow && unreadable.block);
    assert!(!unreadable.always_offered && !unreadable.allow_always);
}

#[test]
fn the_outline_says_which_device_in_a_port_cannot_be_read() {
    let mut stick = row(7, "Stick", "1-1", DeviceTarget::Block);
    stick.unreadable = true;
    let outline = Outline::new(&map_of("vm"), &[stick], None);
    let listed: Vec<&Plugged> = outline
        .entries()
        .flat_map(|entry| &entry.devices)
        .filter(|device| device.handle == Some(7))
        .collect();
    assert!(!listed.is_empty(), "the device is in a port of the map");
    assert!(listed.iter().all(|device| device.unreadable));
    assert!(
        outline
            .entries()
            .flat_map(|entry| &entry.devices)
            .filter(|device| device.handle.is_none())
            .all(|device| !device.unreadable)
    );
}

#[test]
fn a_port_says_what_is_in_it_and_how_it_is_called() {
    let outline = Outline::new(&map_of("vm"), &[], None);
    let mut entry = outline.entries().next().expect("a port").clone();
    entry.devices.clear();
    assert_eq!(entry.contents(), Contents::Empty);
    let plugged = |label: &str| Plugged {
        handle: None,
        label: label.into(),
        state: Some(DeviceTarget::Allow),
        unreadable: false,
    };
    entry.devices = vec![plugged("Mouse")];
    assert_eq!(entry.contents(), Contents::One("Mouse"));
    entry.devices = vec![plugged("Mouse"), plugged("Hub"), plugged("Key")];
    assert_eq!(
        entry.contents(),
        Contents::More {
            first: "Mouse",
            others: 2
        }
    );
    assert_eq!(
        entry.title(),
        Title::Kernel(entry.port.via_ports().map(str::to_owned).collect())
    );
    entry.correction.name = "Left dock".into();
    assert_eq!(entry.title(), Title::Named("Left dock"));
}
