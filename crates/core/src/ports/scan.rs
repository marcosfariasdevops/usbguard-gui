//! Reading the kernel's tree into a [`Map`].

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use super::{ConnectType, Device, Half, Horizontal, Location, Map, Panel, Port, PortId, Vertical};
use crate::devices::text::{LIMIT, sanitize};

/// USB allows five hubs between a root hub and a device; the walk stops a little past that, so a
/// loop in a broken tree ends.
const DEEPEST: usize = 8;

/// The speed, in Mb/s, from which a bus is `SuperSpeed` (USB 3).
const SUPER_SPEED: f32 = 5000.0;

/// Reads the USB tree under `root`, which is `/sys` in the app and a captured tree in tests.
///
/// A tree with no USB bus gives an empty map. An attribute that cannot be read counts as unknown,
/// and a device that vanishes while the tree is read as absent: the next scan, after the daemon's
/// event for it, has the final state.
///
/// # Errors
/// When a directory that is there cannot be listed.
pub fn scan(root: &Path) -> io::Result<Map> {
    let Some(base) = canonical(&root.join("devices"))? else {
        return Ok(Map::default());
    };
    let Some(listing) = list(&root.join("bus/usb/devices"))? else {
        return Ok(Map::default());
    };
    let mut roots = Vec::new();
    for name in listing {
        let Some(bus) = name.strip_prefix("usb").and_then(|n| n.parse::<u32>().ok()) else {
            continue;
        };
        // a link left dangling by a root hub that just went is skipped
        if let Ok(real) = fs::canonicalize(root.join("bus/usb/devices").join(&name)) {
            roots.push((bus, real));
        }
    }
    roots.sort();
    let mut raw = Vec::new();
    for (_, dir) in &roots {
        let Ok(relative) = dir.strip_prefix(&base) else {
            continue;
        };
        let walk = Walk {
            controller: controller_path(relative),
            hub: None,
            prefix: Vec::new(),
            behind_removable: false,
        };
        collect(dir, &walk, 0, &mut raw);
    }
    Ok(assemble(&raw))
}

/// A directory's entry names, sorted; `None` when it does not exist.
fn list(dir: &Path) -> io::Result<Option<Vec<String>>> {
    match fs::read_dir(dir) {
        Ok(entries) => {
            let mut names = entries
                .map(|e| e.map(|e| e.file_name().to_string_lossy().into_owned()))
                .collect::<io::Result<Vec<_>>>()?;
            names.sort();
            Ok(Some(names))
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

fn canonical(path: &Path) -> io::Result<Option<PathBuf>> {
    match fs::canonicalize(path) {
        Ok(p) => Ok(Some(p)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// An attribute's text, trimmed; `None` when it is missing or unreadable.
fn attribute(dir: &Path, name: &str) -> Option<String> {
    fs::read_to_string(dir.join(name))
        .ok()
        .map(|t| t.trim().to_owned())
}

/// The controller's place in the tree: the path from `/sys/devices` to the root hub's parent, each
/// PCI address cut to its slot and function (`0000:02:00.0` is `00.0`), so no bus number is in it.
fn controller_path(root_hub: &Path) -> String {
    let parts: Vec<String> = root_hub
        .parent()
        .into_iter()
        .flat_map(Path::components)
        .map(|c| {
            let part = c.as_os_str().to_string_lossy();
            slot(&part).unwrap_or(&part).to_owned()
        })
        .collect();
    parts.join("/")
}

/// `dddd:bb:ss.f` as `ss.f`.
fn slot(part: &str) -> Option<&str> {
    let mut fields = part.splitn(3, ':');
    let (domain, bus, rest) = (fields.next()?, fields.next()?, fields.next()?);
    let (device, function) = rest.split_once('.')?;
    let hex = |s: &str, n: usize| s.len() == n && s.bytes().all(|b| b.is_ascii_hexdigit());
    (hex(domain, 4)
        && hex(bus, 2)
        && hex(device, 2)
        && function.len() == 1
        && function.bytes().all(|b| (b'0'..=b'7').contains(&b)))
    .then_some(rest)
}

/// Where the walk is: the hub whose ports are read next.
struct Walk {
    controller: String,
    /// The hub's name (`1-1`); `None` for a root hub.
    hub: Option<String>,
    /// The hub's port chain; empty for a root hub.
    prefix: Vec<u32>,
    /// Whether the hub, or one above it, can be unplugged.
    behind_removable: bool,
}

/// One port of one bus, before the halves are joined.
struct Raw {
    dir: PathBuf,
    peer: Option<PathBuf>,
    controller: String,
    chain: Vec<u32>,
    via_port: String,
    super_speed: bool,
    connect_type: ConnectType,
    location: Option<Location>,
    device: Option<Device>,
    hub: Option<String>,
    behind_removable: bool,
}

fn chain_text(chain: &[u32]) -> String {
    chain
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(".")
}

/// Reads the ports of the hub in `dir`, and of every hub in them. A port is a directory
/// `<bus>-<chain>-port<n>` (`usb<bus>-port<n>` on a root hub) in the hub's interface directory
/// (`<bus>-<chain>:1.0`).
fn collect(dir: &Path, walk: &Walk, depth: usize, out: &mut Vec<Raw>) {
    let Some(bus) = attribute(dir, "busnum").and_then(|b| b.parse::<u32>().ok()) else {
        return;
    };
    let super_speed = attribute(dir, "speed")
        .and_then(|s| s.parse::<f32>().ok())
        .is_some_and(|s| s >= SUPER_SPEED);
    let Ok(Some(names)) = list(dir) else {
        return;
    };
    for interface in names.iter().filter(|n| n.contains(':')) {
        let interface_dir = dir.join(interface);
        let Ok(Some(ports)) = list(&interface_dir) else {
            continue;
        };
        for entry in ports {
            let Some(number) = entry
                .rsplit_once("-port")
                .and_then(|(_, n)| n.parse::<u32>().ok())
            else {
                continue;
            };
            let port_dir = interface_dir.join(&entry);
            let mut chain = walk.prefix.clone();
            chain.push(number);
            let via_port = format!("{bus}-{}", chain_text(&chain));
            let connect_type = attribute(&port_dir, "connect_type")
                .map_or(ConnectType::Unknown, |t| ConnectType::parse(&t));
            let device_dir = fs::canonicalize(port_dir.join("device")).ok();
            let device = device_dir.as_deref().and_then(read_device);
            if let (Some(device_dir), Some(_), true) = (&device_dir, &device, depth < DEEPEST) {
                let removable = connect_type != ConnectType::Hardwired
                    && attribute(device_dir, "removable").as_deref() != Some("fixed");
                collect(
                    device_dir,
                    &Walk {
                        controller: walk.controller.clone(),
                        hub: Some(via_port.clone()),
                        prefix: chain.clone(),
                        behind_removable: walk.behind_removable || removable,
                    },
                    depth + 1,
                    out,
                );
            }
            out.push(Raw {
                peer: fs::canonicalize(port_dir.join("peer")).ok(),
                location: location(&port_dir.join("physical_location")),
                dir: port_dir,
                controller: walk.controller.clone(),
                chain,
                via_port,
                super_speed,
                connect_type,
                device,
                hub: walk.hub.clone(),
                behind_removable: walk.behind_removable,
            });
        }
    }
}

fn read_device(dir: &Path) -> Option<Device> {
    let id = |name| u16::from_str_radix(&attribute(dir, name)?, 16).ok();
    Some(Device {
        vendor: id("idVendor")?,
        product: id("idProduct")?,
        name: sanitize(&attribute(dir, "product").unwrap_or_default(), LIMIT),
        hub: attribute(dir, "bDeviceClass").as_deref() == Some("09"),
    })
}

fn location(dir: &Path) -> Option<Location> {
    if !dir.is_dir() {
        return None;
    }
    let text = |name| attribute(dir, name).unwrap_or_default();
    Some(Location {
        panel: Panel::parse(&text("panel")),
        vertical: Vertical::parse(&text("vertical_position")),
        horizontal: Horizontal::parse(&text("horizontal_position")),
        dock: text("dock") == "yes",
        lid: text("lid") == "yes",
    })
}

/// Joins the halves of each socket and names the sockets.
fn assemble(raw: &[Raw]) -> Map {
    let index: HashMap<&Path, usize> = raw
        .iter()
        .enumerate()
        .map(|(i, r)| (r.dir.as_path(), i))
        .collect();
    let mut group_of: Vec<Option<usize>> = vec![None; raw.len()];
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for (i, port) in raw.iter().enumerate() {
        if group_of[i].is_some() {
            continue;
        }
        let mate = port
            .peer
            .as_deref()
            .and_then(|p| index.get(p).copied())
            .filter(|&j| j != i && group_of[j].is_none());
        let mut members = vec![i];
        members.extend(mate);
        // the USB 2 half leads: its chain names the socket
        members.sort_by(|&a, &b| {
            (raw[a].super_speed, &raw[a].via_port).cmp(&(raw[b].super_speed, &raw[b].via_port))
        });
        for &m in &members {
            group_of[m] = Some(groups.len());
        }
        groups.push(members);
    }

    let ids: Vec<PortId> = groups
        .iter()
        .map(|members| {
            let lead = &raw[members[0]];
            let ss = if lead.super_speed { "+ss" } else { "" };
            PortId(format!(
                "{}#{}{ss}",
                lead.controller,
                chain_text(&lead.chain)
            ))
        })
        .collect();
    let by_name: HashMap<&str, usize> = raw
        .iter()
        .enumerate()
        .filter_map(|(i, r)| Some((r.via_port.as_str(), group_of[i]?)))
        .collect();

    let mut order: Vec<usize> = (0..groups.len()).collect();
    order.sort_by(|&a, &b| {
        let (a, b) = (&raw[groups[a][0]], &raw[groups[b][0]]);
        (&a.controller, &a.chain, a.super_speed).cmp(&(&b.controller, &b.chain, b.super_speed))
    });
    let ports = order
        .into_iter()
        .map(|g| {
            let members = &groups[g];
            Port {
                id: ids[g].clone(),
                controller: raw[members[0]].controller.clone(),
                connect_type: members
                    .iter()
                    .map(|&m| raw[m].connect_type)
                    .find(|&c| c != ConnectType::Unknown)
                    .unwrap_or(ConnectType::Unknown),
                location: members.iter().find_map(|&m| raw[m].location),
                halves: members
                    .iter()
                    .map(|&m| Half {
                        via_port: raw[m].via_port.clone(),
                        super_speed: raw[m].super_speed,
                        device: raw[m].device.clone(),
                    })
                    .collect(),
                parent: members
                    .iter()
                    .find_map(|&m| raw[m].hub.as_deref())
                    .and_then(|hub| by_name.get(hub))
                    .map(|&p| ids[p].clone()),
                behind_removable_hub: members.iter().any(|&m| raw[m].behind_removable),
            }
        })
        .collect();
    Map { ports }
}
