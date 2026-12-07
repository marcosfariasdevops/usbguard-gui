//! The ports: read from a laptop's sysfs, corrected by the user (name, side, order, hidden, layouts)
//! with the corrections kept in `ports.toml`, and rule templates written into a preset.

use std::os::unix::fs::symlink;
use std::path::PathBuf;
use std::sync::Arc;

use usbguard_gui_core::active::Status;
use usbguard_gui_core::editor::Action;
use usbguard_gui_core::ports::templates::{Choice, Kind, Shape};
use usbguard_gui_core::ports::{Correction, Entry, PortId, Side, Title};
use usbguard_gui_core::rule::Target;
use usbguard_gui_session::fake::FakeStore;
use usbguard_gui_session::{
    DeviceHandle, Event, LayoutForm, PortCorrection, PortsView, PresetsEvent, Problem,
};

use crate::common::{Frontend, Home, bus};

/// The laptop of the core's port tests: two sockets on the left (the upper and the lower one) and
/// two wired in, with a mouse and a flash drive in the sockets.
const LAPTOP: &str = include_str!("../../../core/tests/data/sysfs/laptop.tree");
const KEYBOARD: &str = "allow id 046d:c31c";

/// `LAPTOP` written to a directory of the home, as the kernel's `/sys`.
fn sysfs(home: &Home) -> PathBuf {
    let root = home.path().join("sys");
    if root.exists() {
        return root;
    }
    for line in LAPTOP
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
    {
        if let Some((path, target)) = line.split_once(" -> ") {
            let link = root.join(path);
            std::fs::create_dir_all(link.parent().unwrap()).unwrap();
            symlink(target, link).unwrap();
        } else if let Some((path, content)) = line.split_once(" = ") {
            let file = root.join(path);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, format!("{content}\n")).unwrap();
        }
    }
    root
}

fn start(home: &Home) -> Frontend {
    let bus = bus(true, &[KEYBOARD]);
    let store = Arc::new(FakeStore::with(&[(
        "saved-desk",
        "Desk",
        &format!("{KEYBOARD}\n"),
    )]));
    Frontend::start_on(home, &bus, store, Some(&sysfs(home)))
}

/// Every port of the view the outline draws, in its sides, unplaced and docked.
fn drawn(view: &PortsView) -> Vec<&Entry> {
    let outline = &view.outline;
    outline
        .sides
        .iter()
        .flat_map(|(_, entries)| entries)
        .chain(&outline.unplaced)
        .chain(&outline.docked)
        .collect()
}

fn side(view: &PortsView, side: Side) -> Vec<&PortId> {
    view.outline
        .sides
        .iter()
        .filter(|(on, _)| *on == side)
        .flat_map(|(_, entries)| entries.iter().map(|entry| &entry.port.id))
        .collect()
}

fn ports(app: &mut Frontend, what: &str, wanted: impl Fn(&PortsView) -> bool) -> PortsView {
    app.until(what, |event| match event {
        Event::Ports(view) if wanted(view) => Some(view.clone()),
        _ => None,
    })
}

fn correct(
    app: &mut Frontend,
    correction: PortCorrection,
    wanted: impl Fn(&PortsView) -> bool,
) -> PortsView {
    app.ui.mark();
    app.ui.session().correct_ports(correction);
    ports(app, "the ports after the correction", wanted)
}

fn corrected<'a>(view: &'a PortsView, id: &PortId) -> Option<&'a Correction> {
    drawn(view)
        .into_iter()
        .find(|entry| entry.port.id == *id)
        .map(|entry| &entry.correction)
}

/// Which devices "Only devices I list" ticks at first: those the daemon lists under the port's own kernel names,
/// and none of the port `other`'s.
fn holds_only_its_own(entry: &Entry, view: &PortsView, other: &PortId) {
    let other = view
        .outline
        .entry(other.as_str())
        .expect("the port is in the tree");
    assert!(entry.port.via_ports().all(|port| entry.holds(port)));
    assert!(other.port.via_ports().all(|port| !entry.holds(port)));
}

#[test]
fn the_ports_are_corrected_and_the_layouts_kept() {
    let home = Home::new();
    let mut app = start(&home);
    app.ui.session().refresh_ports();
    let view = ports(&mut app, "the laptop's two sockets", |view| {
        drawn(view).len() == 2
    });
    let left = side(&view, Side::Left);
    assert_eq!(left.len(), 2, "both sockets are on the left: {view:?}");
    let (upper, lower) = (left[0].clone(), left[1].clone());

    // a name
    let view = correct(
        &mut app,
        PortCorrection::Rename {
            id: upper.clone(),
            name: "Left USB-C".to_owned(),
        },
        |view| view.layouts.current().is_some(),
    );
    assert_eq!(corrected(&view, &upper).unwrap().name, "Left USB-C");
    assert_eq!(view.problem, None);
    // what the page asks of the outline about that port
    let named = view
        .outline
        .entry(upper.as_str())
        .expect("the port is in the tree");
    assert!(named.corrected() && view.outline.corrected());
    assert_eq!(named.title(), Title::Named("Left USB-C"));
    assert_eq!(named.drawn_side(), Some(Side::Left));
    holds_only_its_own(named, &view, &lower);

    // a side, and back to the firmware's
    let view = correct(
        &mut app,
        PortCorrection::Place {
            id: lower.clone(),
            side: Some(Side::Right),
        },
        |view| side(view, Side::Right).len() == 1,
    );
    assert_eq!(side(&view, Side::Right), [&lower]);
    let view = correct(
        &mut app,
        PortCorrection::Place {
            id: lower.clone(),
            side: None,
        },
        |view| side(view, Side::Left).len() == 2,
    );
    assert_eq!(side(&view, Side::Left), [&upper, &lower]);

    // an order along the side
    let view = correct(
        &mut app,
        PortCorrection::Move {
            id: lower.clone(),
            step: -1,
        },
        |view| side(view, Side::Left).first() == Some(&&lower),
    );
    assert_eq!(side(&view, Side::Left), [&lower, &upper]);

    // hidden: off the outline, counted
    let view = correct(
        &mut app,
        PortCorrection::Hide {
            id: upper.clone(),
            hidden: true,
        },
        |view| view.outline.hidden == 1,
    );
    assert_eq!(side(&view, Side::Left), [&lower]);
    let hidden = view
        .outline
        .entry(upper.as_str())
        .expect("a hidden port stays in the tree");
    assert_eq!(hidden.drawn_side(), None);

    // every correction of the layout undone
    let view = correct(&mut app, PortCorrection::Reset(None), |view| {
        view.outline.hidden == 0
    });
    assert_eq!(side(&view, Side::Left), [&upper, &lower]);
    assert_eq!(corrected(&view, &upper), Some(&Correction::default()));

    // layouts: a copy, a name for it, back to the first, and gone
    layouts_are_offered(&view);
    let view = correct(
        &mut app,
        PortCorrection::from_layout_form(LayoutForm::Duplicate, " Desk ")
            .expect("a copy named Desk"),
        |view| view.layouts.layouts.len() == 2,
    );
    assert_eq!(
        (view.layouts.active, view.layouts.names().last()),
        (1, Some("Desk"))
    );
    let view = correct(
        &mut app,
        PortCorrection::from_layout_form(LayoutForm::Rename(view.layouts.active), "Dock")
            .expect("a rename of the active layout"),
        |view| view.layouts.names().any(|name| name == "Dock"),
    );
    assert_eq!(view.layouts.active, 1);
    let view = correct(&mut app, PortCorrection::SwitchLayout(0), |view| {
        view.layouts.active == 0
    });
    assert_eq!(view.layouts.layouts.len(), 2);
    let view = correct(&mut app, PortCorrection::RemoveLayout(1), |view| {
        view.layouts.layouts.len() == 1
    });
    assert_eq!(view.layouts.active, 0);
}

/// What the page offers of the layouts once there is one, and what the layout dialog takes for a name: the answers
/// are core's and the session's, and a frontend binds them.
fn layouts_are_offered(view: &PortsView) {
    assert!(
        view.layouts.has_layout(),
        "the first correction made a layout, so there is one to copy, rename and delete"
    );
    assert!(PortCorrection::layout_name_usable(" Desk "));
    assert!(
        !PortCorrection::layout_name_usable("  "),
        "the dialog's Save stays off for a blank name"
    );
}

#[test]
fn the_corrections_are_read_again_when_the_app_starts_again() {
    let home = Home::new();
    let mut app = start(&home);
    app.ui.session().refresh_ports();
    let view = ports(&mut app, "the sockets", |view| drawn(view).len() == 2);
    let id = side(&view, Side::Left)[0].clone();
    correct(
        &mut app,
        PortCorrection::Rename {
            id: id.clone(),
            name: "Left USB-C".to_owned(),
        },
        |view| corrected(view, &id).is_some_and(|c| c.name == "Left USB-C"),
    );
    drop(app);

    let mut app = start(&home);
    app.ui.session().refresh_ports();
    let view = ports(&mut app, "the sockets with their names", |view| {
        corrected(view, &id).is_some_and(|c| c.name == "Left USB-C")
    });
    assert_eq!(view.problem, None);
}

#[test]
fn a_port_says_which_rules_of_the_policy_name_it() {
    // the lower socket's USB 3 half, as the kernel names it
    const STICK: &str = "allow id 0781:5567 via-port \"2-1\"";
    let home = Home::new();
    let bus = bus(true, &[KEYBOARD, STICK]);
    let store = Arc::new(FakeStore::default());
    let mut app = Frontend::start_on(&home, &bus, store, Some(&sysfs(&home)));
    // the session sends the ports again once the rules are listed: the page asks for nothing
    let view = ports(&mut app, "the ports with the rule", |view| {
        view.details.iter().any(|detail| !detail.rules.is_empty())
    });
    let left = side(&view, Side::Left);
    let (upper, lower) = (left[0], left[1]);
    let named: Vec<&str> = view
        .rules(lower)
        .iter()
        .map(|row| row.raw.as_str())
        .collect();
    assert_eq!(named, [STICK]);
    assert!(view.rules(upper).is_empty(), "{view:?}");
    assert_eq!(
        view.preset, None,
        "no active preset to write a template into"
    );
}

#[test]
fn a_rule_template_for_a_port_is_written_into_the_active_preset() {
    let home = Home::new();
    let mut app = start(&home);
    app.ui.session().refresh_ports();
    let view = ports(&mut app, "the sockets", |view| drawn(view).len() == 2);
    let entry = drawn(&view)[0].clone();
    let via: Vec<String> = entry.port.via_ports().map(str::to_owned).collect();
    assert_ne!(via.len(), 0);

    // the saved preset equals the live rules: applying it writes nothing and still makes it the
    // active one (#289)
    app.library("the saved preset, with Apply", |view| {
        view.can_apply && view.presets.is_saved("saved-desk")
    });
    app.helper_known();
    app.ui.mark();
    app.ui
        .session()
        .apply_preset("saved-desk".to_owned(), false);
    app.until("the preset active", |event| match event {
        Event::Presets(PresetsEvent::Active(view))
            if view.id.as_deref() == Some("saved-desk") && view.status == Status::Active =>
        {
            Some(())
        }
        _ => None,
    });

    // the ports say which preset a template goes into, and offer the connected devices for "Only devices I list"
    let view = ports(&mut app, "the ports with the active preset", |view| {
        view.preset.is_some()
    });
    assert_eq!(view.preset.as_deref(), Some("Desk"));
    assert_eq!(
        view.devices
            .iter()
            .map(|row| row.name.as_str())
            .collect::<Vec<_>>(),
        ["Keyboard"]
    );
    assert_eq!(view.template(&entry.port.id), None);
    assert_eq!(view.rules(&entry.port.id), []);

    // the frontend names the port and what the user chose; the session names the preset and makes the edit
    let template = |app: &mut Frontend, choice: Choice| {
        app.ui.mark();
        let tag = app.ui.session().write_port_template(&entry, choice, false);
        app.until("the template's end", |event| match event {
            Event::Presets(PresetsEvent::Edited {
                tag: done,
                action,
                answer,
                ..
            }) if *done == tag => {
                assert_eq!(*action, Action::PortTemplate);
                Some(answer.problem)
            }
            _ => None,
        })
    };
    let for_the_port = |app: &Frontend| -> Vec<(Option<Target>, String)> {
        app.latest_library()
            .rules("saved-desk")
            .unwrap()
            .rows
            .into_iter()
            .filter(|(row, _)| row.port.contains(&via[0]))
            .map(|(row, _)| (row.target, row.raw))
            .collect()
    };

    // block everything in the port: a rule at the top of the preset that names the port, and the ports are
    // sent again with the template the port has now
    let applied = |app: &mut Frontend, wanted: Option<Shape>| {
        let what = format!("the port's template as {wanted:?}");
        ports(app, &what, |view| {
            view.template(&entry.port.id)
                .map(|applied| applied.template)
                == wanted
        });
    };
    assert_eq!(template(&mut app, Choice::Block), None);
    applied(&mut app, Some(Shape::Block));
    let written = for_the_port(&app);
    assert_eq!(written.len(), 1, "{written:?}");
    assert_eq!(written[0].0, Some(Target::Block));
    let rows = app.latest_library().rules("saved-desk").unwrap().rows;
    assert_eq!(rows[0].0.raw, written[0].1, "the template is at the top");
    // the edit is a draft over the saved preset: the live policy is the saved one's until it is
    // saved and applied
    assert!(app.latest_library().presets.unsaved("saved-desk"));

    // another choice takes the place of the first one, then none
    assert_eq!(template(&mut app, Choice::Kind(Kind::Storage)), None);
    let written = for_the_port(&app);
    // the kind is allowed in the port and the rest of it is blocked
    assert_eq!(
        written
            .iter()
            .map(|(target, _)| *target)
            .collect::<Vec<_>>(),
        [Some(Target::Allow), Some(Target::Block)],
        "{written:?}"
    );
    applied(&mut app, Some(Shape::Kind));
    assert_eq!(template(&mut app, Choice::Remove), None);
    assert_eq!(for_the_port(&app).len(), 0);
    applied(&mut app, None);
    // only a device that is connected can be chosen
    assert_eq!(
        template(&mut app, Choice::Devices(vec![DeviceHandle(9_999)])),
        Some(Problem::Gone)
    );
}
