use super::fixture::Tree;
use super::*;
use crate::daemon::{DeviceHandle, DeviceTarget, Event, Presence};
use crate::rule::{Rule, Target};

const LAPTOP: &str = "pci0000:00/14.0";

fn scan_tree(name: &str) -> Map {
    scan(Tree::load(name).root()).expect("scans")
}

fn id(controller: &str, chain: &str) -> PortId {
    PortId(format!("{controller}#{chain}"))
}

fn port<'a>(map: &'a Map, chain: &str) -> &'a Port {
    map.get(&id(LAPTOP, chain))
        .unwrap_or_else(|| panic!("no port {chain}"))
}

fn names(port: &Port) -> Vec<&str> {
    port.via_ports().collect()
}

#[test]
fn a_vm_has_every_port_without_a_location() {
    let map = scan_tree("vm");
    // two root hubs with 15 ports each, joined by `peer` into 15 sockets
    assert_eq!(map.ports().len(), 15);
    assert!(map.ports().iter().all(|p| p.location.is_none()));
    assert!(map.ports().iter().all(|p| p.halves.len() == 2));
    assert!(
        map.ports()
            .iter()
            .all(|p| p.connect_type == ConnectType::Unknown)
    );
    assert!(map.ports().iter().all(Port::is_external));
    assert!(
        map.ports()
            .iter()
            .all(|p| p.parent.is_none() && !p.behind_removable_hub)
    );
    let first = &map.ports()[0];
    assert_eq!(first.id.as_str(), "pci0000:00/02.1/00.0#1");
    assert_eq!(names(first), ["1-1", "2-1"]);
    assert!(!first.halves[0].super_speed && first.halves[1].super_speed);
}

#[test]
fn empty_ports_are_in_the_map_and_a_device_shows_in_its_port() {
    let map = scan_tree("vm");
    let tablet = &map.ports()[0];
    assert!(!tablet.is_empty());
    let device = tablet.devices().next().expect("a device");
    assert_eq!((device.vendor, device.product), (0x0627, 0x0001));
    assert_eq!(device.name, "QEMU USB Tablet");
    assert!(!device.hub);
    // it is in the USB 2 half only
    assert!(tablet.halves[0].device.is_some() && tablet.halves[1].device.is_none());
    assert!(map.ports()[1..].iter().all(Port::is_empty));
    // port numbers sort as numbers: 10 comes after 9
    let order: Vec<&str> = map
        .ports()
        .iter()
        .map(|p| p.id.as_str().rsplit('#').next().unwrap())
        .collect();
    assert_eq!(order[8..10], ["9", "10"]);
}

#[test]
fn a_laptop_socket_joins_its_usb_2_and_usb_3_halves_by_peer() {
    let map = scan_tree("laptop");
    assert_eq!(map.ports().len(), 4);
    // the USB 3 root hub numbers its ports the other way round: SS port 1 pairs with HS port 2
    assert_eq!(names(port(&map, "1")), ["1-1", "2-2"]);
    assert_eq!(names(port(&map, "2")), ["1-2", "2-1"]);
    // a USB 3 device is in the SuperSpeed half only
    let right = port(&map, "2");
    assert!(right.halves[0].device.is_none());
    let flash = right.halves[1].device.as_ref().expect("the flash drive");
    assert_eq!(
        (flash.vendor, flash.product, flash.name.as_str()),
        (0x0781, 0x5583, "Ultra Fit")
    );
    // and a mouse in the USB 2 one
    assert_eq!(
        port(&map, "1").devices().next().map(|d| d.name.as_str()),
        Some("Optical Mouse")
    );
}

#[test]
fn connect_type_and_location_come_through() {
    let map = scan_tree("laptop");
    assert_eq!(port(&map, "1").connect_type, ConnectType::Hotplug);
    assert!(port(&map, "1").is_external());
    for chain in ["3", "4"] {
        assert_eq!(port(&map, chain).connect_type, ConnectType::Hardwired);
        assert!(!port(&map, chain).is_external());
    }
    assert_eq!(
        port(&map, "1").location,
        Some(Location {
            panel: Panel::Left,
            vertical: Vertical::Upper,
            horizontal: Horizontal::Left,
            dock: false,
            lid: false,
        })
    );
    // the location is read from either half
    assert_eq!(
        port(&map, "2").location.map(|l| l.vertical),
        Some(Vertical::Lower)
    );
    // a port the firmware says nothing about has none
    assert_eq!(port(&map, "4").location, None);
}

#[test]
fn a_dock_is_flagged_and_its_ports_are_behind_the_socket_it_is_in() {
    let map = scan_tree("dock");
    let socket = id(LAPTOP, "1");
    let dock_ports: Vec<&Port> = map.children(&socket).collect();
    assert_eq!(dock_ports.len(), 4);
    assert!(dock_ports.iter().all(|p| p.behind_removable_hub));
    // the dock is a hub in both halves of its socket
    assert!(port(&map, "1").devices().all(|d| d.hub));
    assert_eq!(port(&map, "1").devices().count(), 2);
    // its ports are named by the chain through it, one name per bus
    assert_eq!(names(port(&map, "1.3")), ["1-1.3", "2-2.3"]);
    assert_eq!(
        map.port_of("2-2.3").map(|p| &p.id),
        Some(&id(LAPTOP, "1.3"))
    );
    let keyboard = port(&map, "1.2");
    assert_eq!(
        keyboard.devices().next().map(|d| d.name.as_str()),
        Some("USB Keyboard")
    );
    let ssd = port(&map, "1.3");
    assert_eq!(
        ssd.devices().next().map(|d| d.name.as_str()),
        Some("Portable SSD")
    );
    assert!(port(&map, "1.1").is_empty());
    // the laptop's own sockets are not behind anything
    for chain in ["1", "2", "3", "4"] {
        assert!(!port(&map, chain).behind_removable_hub);
        assert_eq!(port(&map, chain).parent, None);
    }
}

#[test]
fn a_hub_wired_into_the_computer_is_not_a_dock() {
    let map = scan_tree("dock");
    let internal = id(LAPTOP, "3");
    let behind: Vec<&Port> = map.children(&internal).collect();
    assert_eq!(behind.len(), 2);
    assert!(behind.iter().all(|p| !p.behind_removable_hub));
    assert_eq!(behind[0].connect_type, ConnectType::Hardwired);
    assert_eq!(
        behind[0].devices().next().map(|d| d.name.as_str()),
        Some("Integrated Camera")
    );
    // an unknown type counts as external
    assert!(behind[1].is_external() && behind[1].is_empty());
}

#[test]
fn a_port_has_the_same_id_after_the_buses_are_numbered_differently() {
    let before = scan_tree("dock");
    let after = scan_tree("dock-renumbered");
    let ids = |m: &Map| m.ports().iter().map(|p| p.id.clone()).collect::<Vec<_>>();
    assert_eq!(ids(&before).len(), 10);
    assert_eq!(ids(&before), ids(&after));
    // the kernel's names for the same socket did change, and the USB 3 root hub took bus 3
    assert_eq!(names(port(&before, "1")), ["1-1", "2-2"]);
    assert_eq!(names(port(&after, "1")), ["4-1", "3-2"]);
    assert_eq!(names(port(&after, "1.3")), ["4-1.3", "3-2.3"]);
    // so is what is where, by id
    for (a, b) in before.ports().iter().zip(after.ports()) {
        assert_eq!(a.parent, b.parent);
        assert_eq!(a.connect_type, b.connect_type);
        assert_eq!(a.location, b.location);
        assert_eq!(
            a.devices().collect::<Vec<_>>(),
            b.devices().collect::<Vec<_>>()
        );
    }
}

#[test]
fn the_id_does_not_hold_a_pci_bus_number() {
    let map = scan_tree("vm");
    // the controller is at 0000:02:00.0 behind the bridge at 0000:00:02.1
    assert_eq!(map.ports()[0].controller, "pci0000:00/02.1/00.0");
}

#[test]
fn a_port_without_a_peer_stands_alone_and_a_usb_3_only_one_is_marked() {
    let tree = Tree::load("vm");
    let usb1 = "devices/pci0000:00/0000:00:02.1/0000:02:00.0/usb1/1-0:1.0/usb1-port1";
    let usb2 = "devices/pci0000:00/0000:00:02.1/0000:02:00.0/usb2/2-0:1.0/usb2-port1";
    tree.remove(&format!("{usb1}/peer"));
    tree.remove(&format!("{usb2}/peer"));
    let map = scan(tree.root()).expect("scans");
    assert_eq!(map.ports().len(), 16);
    let alone = map.port_of("1-1").expect("the USB 2 port");
    assert_eq!(alone.id.as_str(), "pci0000:00/02.1/00.0#1");
    assert_eq!(alone.halves.len(), 1);
    let ss = map.port_of("2-1").expect("the USB 3 port");
    assert_eq!(ss.id.as_str(), "pci0000:00/02.1/00.0#1+ss");
    assert_eq!(ss.halves.len(), 1);
    assert!(ss.halves[0].super_speed);
}

#[test]
fn a_device_unplugged_changes_the_map_and_the_rest_stays() {
    let tree = Tree::load("laptop");
    let before = scan(tree.root()).expect("scans");
    let flash = "devices/pci0000:00/0000:00:14.0/usb2/2-0:1.0/usb2-port1/device";
    tree.remove(flash);
    let after = scan(tree.root()).expect("scans");
    assert_ne!(before, after);
    assert!(port(&after, "2").is_empty());
    assert_eq!(after.ports().len(), before.ports().len());
    assert_eq!(scan(tree.root()).expect("scans"), after);
}

#[test]
fn a_device_name_is_made_safe() {
    let tree = Tree::load("laptop");
    tree.write(
        "devices/pci0000:00/0000:00:14.0/usb1/1-1/product",
        "Mouse\u{202e}\nfdp.exe",
    );
    let map = scan(tree.root()).expect("scans");
    let name = &port(&map, "1").devices().next().expect("the mouse").name;
    assert_eq!(name, "Mouse fdp.exe");
}

#[test]
fn values_the_kernel_adds_later_read_as_unknown() {
    let tree = Tree::load("laptop");
    let dir = "devices/pci0000:00/0000:00:14.0/usb1/1-0:1.0/usb1-port1";
    tree.write(&format!("{dir}/connect_type"), "wormhole");
    // its USB 3 half says the same, as the two do on real hardware
    let peer = "devices/pci0000:00/0000:00:14.0/usb2/2-0:1.0/usb2-port2";
    tree.write(&format!("{peer}/connect_type"), "wormhole");
    tree.write(&format!("{dir}/physical_location/panel"), "inside");
    tree.write(&format!("{dir}/physical_location/dock"), "yes");
    let map = scan(tree.root()).expect("scans");
    assert_eq!(port(&map, "1").connect_type, ConnectType::Unknown);
    let location = port(&map, "1").location.expect("a location");
    assert_eq!(location.panel, Panel::Unknown);
    assert!(location.dock && !location.lid);
}

#[test]
fn a_computer_without_usb_has_no_ports() {
    let dir = std::env::temp_dir().join(format!("usbguard-gui-sysfs-none-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("devices")).expect("creates");
    assert_eq!(scan(&dir).expect("scans"), Map::default());
    std::fs::remove_dir_all(&dir).expect("removes");
    assert_eq!(scan(&dir).expect("scans"), Map::default());
}

fn presence(presence: Presence) -> Event {
    Event::DevicePresenceChanged {
        device: DeviceHandle(7),
        presence,
        target: DeviceTarget::Block,
        rule: Rule::new(Target::Block),
        unreadable: None,
    }
}

#[test]
fn a_device_coming_or_going_and_a_restarted_daemon_call_for_a_scan() {
    assert!(rescan_needed(&presence(Presence::Insert)));
    assert!(rescan_needed(&presence(Presence::Remove)));
    assert!(rescan_needed(&Event::DaemonStarted));
    // a change of authorization does not move anything
    assert!(!rescan_needed(&presence(Presence::Update)));
    assert!(!rescan_needed(&Event::DaemonStopped));
    assert!(!rescan_needed(&Event::ParameterChanged {
        name: "InsertedDevicePolicy".into(),
        old: "block".into(),
        new: "apply-policy".into(),
    }));
}
