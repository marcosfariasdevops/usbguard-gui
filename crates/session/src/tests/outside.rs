//! The status icon and the notifications through a running session, against the fake desktop and
//! the fake daemon (ADR 0008, ADR 0011, ADR 0024, ADR 0025): what each shows, in which words, and
//! what a chosen item or button does. The words are the catalog's English: the fake desktop has no
//! adapter of its own, except where a test gives it one.

use std::time::Duration;

use usbguard_gui_core::connection::fake::FakeBus;
use usbguard_gui_core::daemon::{
    Call, Daemon, DeviceHandle, DeviceTarget, Failure, Parameter, PluggedDevice,
};
use usbguard_gui_core::desktop::{Look, MenuItem, Note, NoteAction};
use usbguard_gui_core::devices::{Action, Outcome};
use usbguard_gui_core::protection::{Protection, Wanted};
use usbguard_gui_core::rule::InterfaceType;
use usbguard_gui_core::text::Message;

use super::{Frontend, START, bus_with_helper};
use crate::desktop::Heard;
use crate::desktop::fake::{FakeDesktop, Shown};
use crate::{DeviceAsk, DeviceChoice, Event, Launch, Order};

/// Runs the UI thread until the fake desktop has shown, after the first `from` things it showed,
/// one that `wanted` takes; returns what it took.
fn wait_for<T>(
    ui: &mut Frontend,
    desktop: &FakeDesktop,
    from: usize,
    what: &str,
    wanted: impl Fn(&Shown) -> Option<T>,
) -> T {
    let mut found = None;
    ui.settle(what, || {
        found = desktop.shown().iter().skip(from).find_map(&wanted);
        found.is_some()
    });
    found.unwrap_or_else(|| unreachable!("settled without {what}"))
}

/// The first status icon shown after `from` that `wanted` takes.
fn icon(
    ui: &mut Frontend,
    desktop: &FakeDesktop,
    from: usize,
    wanted: impl Fn(&Look, &[MenuItem]) -> bool,
) -> (Look, Vec<MenuItem>) {
    wait_for(ui, desktop, from, "status icon", |shown| match shown {
        Shown::StatusIcon(look, menu) if wanted(look, menu) => Some((look.clone(), menu.clone())),
        _ => None,
    })
}

/// The first notification `key` shown after `from`.
fn note(ui: &mut Frontend, desktop: &FakeDesktop, from: usize, key: &str) -> Note {
    wait_for(ui, desktop, from, key, |shown| match shown {
        Shown::Notification(shown, note) if shown == key => Some(note.clone()),
        _ => None,
    })
}

/// The notifications shown after `from`, by key.
fn notes(desktop: &FakeDesktop, from: usize) -> Vec<(String, Note)> {
    desktop
        .shown()
        .into_iter()
        .skip(from)
        .filter_map(|shown| match shown {
            Shown::Notification(key, note) => Some((key, note)),
            _ => None,
        })
        .collect()
}

fn item(key: &str, label: &str, icon: &str) -> MenuItem {
    MenuItem {
        key: key.to_owned(),
        label: label.to_owned(),
        icon: icon.to_owned(),
        enabled: true,
        checked: None,
        separator: false,
        children: Vec::new(),
    }
}

fn separator() -> MenuItem {
    MenuItem {
        separator: true,
        ..item("", "", "")
    }
}

fn button(key: &str, label: &str) -> NoteAction {
    NoteAction {
        key: key.to_owned(),
        label: label.to_owned(),
    }
}

fn device_key(handle: DeviceHandle) -> String {
    format!("device-{}", handle.0)
}

/// A storage stick: no input device.
fn stick() -> PluggedDevice {
    let mut stick = PluggedDevice::new(0x0781, 0x5567, "Cruzer");
    stick.interfaces = vec![InterfaceType::Protocol(8, 6, 0x50)];
    stick
}

/// The handle of the device the rows name `name`, once they have it.
fn handle_of(ui: &mut Frontend, name: &str) -> DeviceHandle {
    ui.until(name, |event| match event {
        Event::Devices { rows, .. } => rows
            .iter()
            .find(|row| row.label() == name)
            .map(|row| row.handle),
        _ => None,
    })
}

fn protection(ui: &mut Frontend, shown: Protection) {
    ui.protection(&format!("{shown:?}"), |view| view.shown == Some(shown));
}

fn pause_menu(enabled: bool) -> MenuItem {
    MenuItem {
        enabled,
        children: vec![
            item("pause:5", "For 5 minutes", ""),
            item("pause:15", "For 15 minutes", ""),
            item("pause:60", "For 1 hour", ""),
        ],
        ..item("", "Paused", "security-low")
    }
}

/// The menu while connected, with `now` (Protected or Locked) checked and `devices` listed.
fn menu(now: Protection, can_pause: bool, devices: Vec<MenuItem>) -> Vec<MenuItem> {
    vec![
        item("open", "Open USBGuard GUI", "window"),
        separator(),
        MenuItem {
            checked: Some(now == Protection::Protected),
            enabled: now != Protection::Protected,
            ..item("protected", "Protected", "")
        },
        MenuItem {
            checked: Some(now == Protection::Locked),
            enabled: now != Protection::Locked,
            ..item("locked", "Locked", "")
        },
        pause_menu(can_pause),
        separator(),
        MenuItem {
            enabled: !devices.is_empty(),
            children: devices,
            ..item("", "Devices", "drive-removable-media-usb")
        },
        separator(),
        item("quit", "Quit", "application-exit"),
    ]
}

#[test]
fn the_status_icon_shows_the_state_and_a_menu_of_states_devices_and_quit() {
    let bus = bus_with_helper();
    let desktop = FakeDesktop::default();
    let mut ui = Frontend::start_with(&bus, desktop.desktop(true), None);
    ui.connected();
    let keyboard = handle_of(&mut ui, "Keyboard");
    let (look, shown) = icon(&mut ui, &desktop, 0, |look, menu| {
        look.icon == "security-high" && menu[4].enabled
    });
    assert_eq!(
        look,
        Look {
            icon: "security-high".to_owned(),
            title: "USBGuard GUI: Protected".to_owned(),
            tooltip: "USBGuard decides by the policy; unknown devices are blocked.".to_owned(),
            attention: false,
        }
    );
    assert_eq!(
        shown,
        menu(
            Protection::Protected,
            true,
            vec![item(
                &format!("device:{}", keyboard.0),
                "Keyboard (Blocked)",
                ""
            )]
        )
    );

    // a device plugged in and blocked joins the menu
    let from = desktop.shown().len();
    let stick = bus.fake.plug(stick());
    let (_, shown) = icon(&mut ui, &desktop, from, |_, menu| {
        menu[6].children.len() == 2
    });
    assert_eq!(
        shown[6].children[1],
        item(&format!("device:{}", stick.0), "Cruzer (Blocked)", "")
    );

    // not connected: the warning, and nothing to choose but Open, the devices and Quit
    let from = desktop.shown().len();
    bus.stop();
    let (look, shown) = icon(&mut ui, &desktop, from, |look, _| {
        look.icon == "dialog-warning"
    });
    assert_eq!(look.title, "USBGuard GUI: Not connected");
    assert_eq!(look.tooltip, "The app cannot reach the USBGuard service.");
    assert!(!shown[2].enabled && !shown[3].enabled && !shown[4].enabled);
}

#[test]
fn paused_shows_how_long_it_has_left_and_custom_is_shown_as_it_is() {
    let bus = bus_with_helper();
    let desktop = FakeDesktop::default();
    let mut ui = Frontend::start_with(&bus, desktop.desktop(true), None);
    ui.connected();
    protection(&mut ui, Protection::Protected);
    let from = desktop.shown().len();
    desktop.hear(Heard::MenuChosen("pause:5".to_owned()));
    let (look, shown) = icon(&mut ui, &desktop, from, |look, _| {
        look.icon == "security-low"
    });
    assert_eq!(
        look,
        Look {
            icon: "security-low".to_owned(),
            title: "USBGuard GUI: Paused (Paused ends on its own in 5 minutes.)".to_owned(),
            tooltip: "Devices no rule matches are allowed when plugged in. Block rules still apply. Paused ends on its own in 5 minutes.".to_owned(),
            attention: true,
        }
    );
    assert_eq!(
        shown[4],
        MenuItem {
            checked: Some(true),
            enabled: false,
            ..item("", "Paused (Paused ends on its own in 5 minutes.)", "")
        }
    );
    // the time left as the clock moves, rounded up, and then ending
    let from = desktop.shown().len();
    ui.set_now(START + 61);
    icon(&mut ui, &desktop, from, |look, _| {
        look.title == "USBGuard GUI: Paused (Paused ends on its own in 4 minutes.)"
    });
    let from = desktop.shown().len();
    ui.set_now(START + 5 * 60);
    icon(&mut ui, &desktop, from, |look, _| {
        look.title == "USBGuard GUI: Paused (Paused is ending now.)"
    });
}

#[test]
fn custom_offers_no_protected_to_go_back_to() {
    // a baseline that allows unknown devices: an administrator's own
    let bus = bus_with_helper();
    futures_executor::block_on(
        bus.fake
            .set_parameter(Parameter::ImplicitPolicyTarget(DeviceTarget::Allow)),
    )
    .unwrap();
    let desktop = FakeDesktop::default();
    let mut ui = Frontend::start_with(&bus, desktop.desktop(true), None);
    ui.connected();
    protection(&mut ui, Protection::Custom);
    let (look, shown) = icon(&mut ui, &desktop, 0, |look, _| {
        look.icon == "security-medium"
    });
    assert_eq!(look.title, "USBGuard GUI: Custom");
    assert!(!look.attention);
    assert_eq!(
        shown[2],
        MenuItem {
            checked: Some(false),
            enabled: false,
            ..item("protected", "Protected", "")
        }
    );
    assert_eq!(
        shown[4],
        MenuItem {
            checked: Some(true),
            enabled: false,
            ..item("", "Custom", "")
        }
    );
}

#[test]
fn without_the_helper_paused_is_not_offered_in_the_menu() {
    let bus = FakeBus::new(true, true);
    let desktop = FakeDesktop::default();
    let mut ui = Frontend::start_with(&bus, desktop.desktop(true), None);
    ui.connected();
    ui.until("no helper state", |event| {
        (*event == Event::Helper(None)).then_some(())
    });
    let (_, shown) = icon(&mut ui, &desktop, 0, |look, _| look.icon == "security-high");
    assert_eq!(shown[4], pause_menu(false));
}

#[test]
fn a_chosen_item_does_what_it_says() {
    let bus = bus_with_helper();
    let desktop = FakeDesktop::default();
    let mut ui = Frontend::start_with(&bus, desktop.desktop(true), None);
    ui.connected();
    let keyboard = handle_of(&mut ui, "Keyboard");
    protection(&mut ui, Protection::Protected);

    ui.mark();
    desktop.hear(Heard::MenuChosen("locked".to_owned()));
    protection(&mut ui, Protection::Locked);
    let from = desktop.shown().len();
    desktop.hear(Heard::MenuChosen("protected".to_owned()));
    protection(&mut ui, Protection::Protected);
    icon(&mut ui, &desktop, from, |look, _| {
        look.icon == "security-high"
    });

    // the window: Open and a click bring it to the front, or hide it when it is there already
    ui.mark();
    desktop.hear(Heard::MenuChosen("open".to_owned()));
    assert_eq!(super::window::order(&mut ui, "open"), Order::Show);
    ui.session.window_shown(true);
    ui.session.window_active(true);
    ui.mark();
    desktop.hear(Heard::StatusIconClicked);
    assert_eq!(super::window::order(&mut ui, "a click"), Order::Hide);
    ui.session.window_shown(false);
    ui.session.window_active(false);
    ui.mark();
    desktop.hear(Heard::StatusIconClicked);
    assert_eq!(super::window::order(&mut ui, "a click"), Order::Show);

    // a device: shown in the window; Quit: asked first
    ui.mark();
    desktop.hear(Heard::MenuChosen(format!("device:{}", keyboard.0)));
    assert_eq!(
        super::window::order(&mut ui, "the device"),
        Order::ShowDevice {
            handle: keyboard,
            ask: DeviceAsk::Look,
            raise: true,
        }
    );
    ui.mark();
    desktop.hear(Heard::MenuChosen("quit".to_owned()));
    assert!(matches!(
        super::window::order(&mut ui, "the question"),
        Order::ConfirmQuit(_)
    ));
}

#[test]
fn a_failed_change_of_state_keeps_the_error_until_one_succeeds() {
    let bus = bus_with_helper();
    let desktop = FakeDesktop::default();
    let mut ui = Frontend::start_with(&bus, desktop.desktop(true), None);
    ui.connected();
    protection(&mut ui, Protection::Protected);

    // the change fails: an error, never the state before
    // through the Helper, then through the daemon's own prompt
    bus.fake.fail_next(Call::SetParameter, Failure::Fails);
    bus.fake.fail_next(Call::SetParameter, Failure::Fails);
    ui.mark();
    let from = desktop.shown().len();
    desktop.hear(Heard::MenuChosen("locked".to_owned()));
    let outcome = ui.until("the outcome", |event| match event {
        Event::Protected { outcome, .. } => Some(outcome.clone()),
        _ => None,
    });
    assert_eq!(outcome.key(), "error", "{outcome:?}");
    let (look, _) = icon(&mut ui, &desktop, from, |look, _| {
        look.icon == "dialog-error"
    });
    assert_eq!(
        look,
        Look {
            icon: "dialog-error".to_owned(),
            title: "USBGuard GUI: Protection could not be turned back on".to_owned(),
            tooltip: "Protection could not be turned back on: the system reported an error"
                .to_owned(),
            attention: true,
        }
    );
    // it stays while nothing else changes
    ui.run_for(Duration::from_millis(100));
    assert!(matches!(
        desktop.shown().last(),
        Some(Shown::StatusIcon(look, _)) if look.icon == "dialog-error"
    ));

    // a later change that succeeds ends it
    let from = desktop.shown().len();
    desktop.hear(Heard::MenuChosen("locked".to_owned()));
    icon(&mut ui, &desktop, from, |look, _| {
        look.icon == "object-locked"
    });
}

#[test]
fn the_frontends_adapter_writes_the_words() {
    let bus = bus_with_helper();
    let desktop = FakeDesktop::default();
    let mut parts = desktop.desktop(true);
    parts.words =
        Some(|message: &Message| usbguard_gui_core::text::show(message).text.to_uppercase());
    let mut ui = Frontend::start_with(&bus, parts, None);
    ui.connected();
    let (look, shown) = icon(&mut ui, &desktop, 0, |look, _| look.icon == "security-high");
    assert_eq!(look.title, "USBGUARD GUI: PROTECTED");
    assert_eq!(shown[0].label, "OPEN USBGUARD GUI");
    let from = desktop.shown().len();
    let stick = bus.fake.plug(stick());
    let shown = note(&mut ui, &desktop, from, &device_key(stick));
    assert_eq!(shown.actions[1], button("always", "ALLOW ALWAYS…"));
}

#[test]
fn a_blocked_device_is_told_with_allow_allow_always_and_block() {
    let bus = bus_with_helper();
    let desktop = FakeDesktop::default();
    let mut ui = Frontend::start_with(&bus, desktop.desktop(true), None);
    ui.connected();
    let stick = bus.fake.plug(stick());
    assert_eq!(
        note(&mut ui, &desktop, 0, &device_key(stick)),
        Note {
            title: "USB device blocked".to_owned(),
            body: "“Cruzer” (Storage), in port 1-1".to_owned(),
            icon: "drive-removable-media-usb".to_owned(),
            actions: vec![
                button("allow", "Allow"),
                button("always", "Allow always…"),
                button("block", "Block"),
            ],
            urgent: false,
        }
    );
}

#[test]
fn a_second_keyboard_is_urgent_and_says_why() {
    let bus = bus_with_helper();
    let desktop = FakeDesktop::default();
    let mut ui = Frontend::start_with(&bus, desktop.desktop(true), None);
    ui.connected();
    let second = bus
        .fake
        .plug(PluggedDevice::new(0x1234, 0x0001, "Other keyboard"));
    let shown = note(&mut ui, &desktop, 0, &device_key(second));
    assert_eq!(shown.title, "Second keyboard blocked");
    assert_eq!(
        shown.body,
        "“Other keyboard” (Keyboard), in port 1-1\n\nIt says it is a keyboard, and a keyboard is already connected. A device that types can take control of this computer: allow it only if you plugged in a keyboard yourself."
    );
    assert_eq!(shown.icon, "input-keyboard");
    assert!(shown.urgent);
    assert_eq!(shown.actions.len(), 3);
}

#[test]
fn no_buttons_while_the_screen_is_locked() {
    let bus = bus_with_helper();
    let desktop = FakeDesktop::default();
    let mut ui = Frontend::start_with(&bus, desktop.desktop(true), None);
    ui.connected();
    desktop.hear(Heard::ScreenLocked(true));
    ui.until("the screen locked", |event| {
        (*event == Event::ScreenLocked(true)).then_some(())
    });
    let stick = bus.fake.plug(stick());
    let shown = note(&mut ui, &desktop, 0, &device_key(stick));
    assert_eq!(shown.title, "USB device blocked");
    assert_eq!(shown.actions, []);
}

#[test]
fn allow_from_a_notification_acts_and_allow_always_asks_in_the_window() {
    let bus = bus_with_helper();
    let desktop = FakeDesktop::default();
    let mut ui = Frontend::start_with(&bus, desktop.desktop(true), None);
    ui.connected();
    let stick = bus.fake.plug(stick());
    note(&mut ui, &desktop, 0, &device_key(stick));

    ui.mark();
    let from = desktop.shown().len();
    desktop.hear(Heard::NotificationAction {
        key: device_key(stick),
        action: "allow".to_owned(),
    });
    let outcome = ui.until("Allow to end", |event| match event {
        Event::DeviceFinished {
            handle,
            action: Action::Allow,
            outcome,
            ..
        } if *handle == stick => Some(outcome.clone()),
        _ => None,
    });
    assert_eq!(outcome, Outcome::Done);
    assert_eq!(
        super::window::orders(&ui),
        [Order::ShowDevice {
            handle: stick,
            ask: DeviceAsk::Nothing,
            raise: false,
        }]
    );
    assert_eq!(
        desktop.shown().get(from),
        Some(&Shown::Withdrawn(device_key(stick)))
    );

    // Allow always asks its question in the window, the body shows the device
    ui.mark();
    desktop.hear(Heard::NotificationAction {
        key: device_key(stick),
        action: "always".to_owned(),
    });
    assert_eq!(
        super::window::order(&mut ui, "the question"),
        Order::ShowDevice {
            handle: stick,
            ask: DeviceAsk::AllowAlways,
            raise: true,
        }
    );
    ui.mark();
    desktop.hear(Heard::NotificationAction {
        key: device_key(stick),
        action: "default".to_owned(),
    });
    assert_eq!(
        super::window::order(&mut ui, "the device"),
        Order::ShowDevice {
            handle: stick,
            ask: DeviceAsk::Look,
            raise: true,
        }
    );
    // from another page of the window, the same
    ui.mark();
    ui.session.choose_device(stick, DeviceChoice::AllowAlways);
    assert_eq!(
        super::window::order(&mut ui, "the question"),
        Order::ShowDevice {
            handle: stick,
            ask: DeviceAsk::AllowAlways,
            raise: true,
        }
    );
}

#[test]
fn a_notification_whose_device_left_is_withdrawn_and_a_click_on_it_acts_on_nothing() {
    let bus = bus_with_helper();
    let desktop = FakeDesktop::default();
    let mut ui = Frontend::start_with(&bus, desktop.desktop(true), None);
    ui.connected();
    let stick = bus.fake.plug(stick());
    note(&mut ui, &desktop, 0, &device_key(stick));
    let from = desktop.shown().len();
    bus.fake.unplug(stick);
    wait_for(&mut ui, &desktop, from, "the withdrawal", |shown| {
        (*shown == Shown::Withdrawn(device_key(stick))).then_some(())
    });

    // the desktop delivers a click on it all the same
    ui.mark();
    let from = desktop.shown().len();
    desktop.hear(Heard::NotificationAction {
        key: device_key(stick),
        action: "allow".to_owned(),
    });
    let shown = note(&mut ui, &desktop, from, &format!("result-{}", stick.0));
    assert_eq!(
        shown,
        Note {
            title: "Device not changed".to_owned(),
            body: "“Cruzer” is no longer connected, so nothing was changed.".to_owned(),
            icon: "dialog-error".to_owned(),
            actions: Vec::new(),
            urgent: false,
        }
    );
    ui.run_for(Duration::from_millis(100));
    assert!(
        !ui.seen[ui.since..]
            .iter()
            .any(|event| matches!(event, Event::Busy(_) | Event::DeviceFinished { .. })),
        "acted: {:#?}",
        &ui.seen[ui.since..]
    );
}

#[test]
fn a_late_click_after_the_daemon_restarted_acts_on_nothing_when_the_handle_is_another_devices() {
    let bus = bus_with_helper();
    let desktop = FakeDesktop::default();
    let mut ui = Frontend::start_with(&bus, desktop.desktop(true), None);
    ui.connected();
    let stick = bus.fake.plug(stick());
    note(&mut ui, &desktop, 0, &device_key(stick));

    // the daemon goes away: the notification is withdrawn
    let from = desktop.shown().len();
    ui.mark();
    bus.stop();
    wait_for(&mut ui, &desktop, from, "the withdrawal", |shown| {
        (*shown == Shown::Withdrawn(device_key(stick))).then_some(())
    });
    ui.until("not running", |event| {
        (*event == Event::Connection(usbguard_gui_core::connection::State::NotRunning))
            .then_some(())
    });
    ui.until("the rules cleared", |event| {
        (*event == Event::Rules(crate::Rules::Cleared)).then_some(())
    });
    ui.protection("no state while not connected", |view| view.shown.is_none());
    // it comes back numbering from the start, with another device where the stick was
    bus.fake.unplug(stick);
    let mut other = self::stick();
    other.name = "Ultra".to_owned();
    other.hash = "hash-ultra".to_owned();
    let _ultra = bus.fake.plug(other);
    bus.fake.number_devices_from(DeviceHandle(1));
    ui.mark();
    bus.start();
    assert_eq!(
        handle_of(&mut ui, "Ultra"),
        stick,
        "the handle is the other device's now"
    );

    // the desktop delivers a click on the old notification all the same
    ui.mark();
    let from = desktop.shown().len();
    desktop.hear(Heard::NotificationAction {
        key: device_key(stick),
        action: "allow".to_owned(),
    });
    let shown = note(&mut ui, &desktop, from, &format!("result-{}", stick.0));
    assert_eq!(
        shown.body,
        "“Cruzer” is no longer connected, so nothing was changed."
    );
    ui.run_for(Duration::from_millis(100));
    assert!(
        !ui.seen[ui.since..]
            .iter()
            .any(|event| matches!(event, Event::Busy(_) | Event::DeviceFinished { .. })),
        "acted: {:#?}",
        &ui.seen[ui.since..]
    );
}

#[test]
fn a_click_while_another_change_waits_for_its_password_shows_it_again_and_says_so() {
    let bus = bus_with_helper();
    let desktop = FakeDesktop::default();
    let mut ui = Frontend::start_with(&bus, desktop.desktop(true), None);
    ui.connected();
    let first = bus.fake.plug(stick());
    let mut other = stick();
    other.name = "Ultra".to_owned();
    other.hash = "hash-ultra".to_owned();
    let second = bus.fake.plug(other);
    note(&mut ui, &desktop, 0, &device_key(first));
    let shown = note(&mut ui, &desktop, 0, &device_key(second));

    bus.fake.hold_next(Call::ApplyDevicePolicy);
    desktop.hear(Heard::NotificationAction {
        key: device_key(first),
        action: "allow".to_owned(),
    });
    ui.until("busy", |event| (*event == Event::Busy(true)).then_some(()));
    let from = desktop.shown().len();
    desktop.hear(Heard::NotificationAction {
        key: device_key(second),
        action: "block".to_owned(),
    });
    let busy = note(&mut ui, &desktop, from, "busy");
    assert_eq!(
        busy,
        Note {
            title: "Device not changed".to_owned(),
            body: "Another change is waiting for the password. Try again when it is done."
                .to_owned(),
            icon: "dialog-password".to_owned(),
            actions: Vec::new(),
            urgent: false,
        }
    );
    assert_eq!(
        notes(&desktop, from),
        [(device_key(second), shown), ("busy".to_owned(), busy)]
    );
    // the window says it the same way when a change is asked from it
    ui.mark();
    ui.session.choose_device(second, DeviceChoice::Allow);
    assert_eq!(
        super::window::order(&mut ui, "the sentence"),
        Order::Say(Message::NoteBusy)
    );
    bus.fake.release();
}

#[test]
fn an_action_that_fails_while_the_window_is_hidden_gets_a_notification_of_its_own() {
    let bus = bus_with_helper();
    let desktop = FakeDesktop::default();
    let mut ui = Frontend::start_with(&bus, desktop.desktop(true), None);
    ui.connected();
    let stick = bus.fake.plug(stick());
    note(&mut ui, &desktop, 0, &device_key(stick));
    bus.fake
        .fail_next(Call::ApplyDevicePolicy, Failure::PolkitDenied);
    let from = desktop.shown().len();
    desktop.hear(Heard::NotificationAction {
        key: device_key(stick),
        action: "allow".to_owned(),
    });
    assert_eq!(
        note(&mut ui, &desktop, from, &format!("result-{}", stick.0)),
        Note {
            title: "Device not changed".to_owned(),
            body: "“Cruzer” was not changed: the password prompt was refused or cancelled."
                .to_owned(),
            icon: "dialog-error".to_owned(),
            actions: Vec::new(),
            urgent: false,
        }
    );

    // with the window on screen, the window says it
    ui.session.window_shown(true);
    let from = desktop.shown().len();
    bus.fake
        .fail_next(Call::ApplyDevicePolicy, Failure::PolkitDenied);
    ui.mark();
    desktop.hear(Heard::NotificationAction {
        key: device_key(stick),
        action: "block".to_owned(),
    });
    ui.until("Block to end", |event| {
        matches!(event, Event::DeviceFinished { .. }).then_some(())
    });
    ui.run_for(Duration::from_millis(100));
    assert_eq!(notes(&desktop, from), []);
}

#[test]
fn an_input_device_let_in_while_paused_is_told_at_once_and_the_rest_when_it_ends() {
    let bus = bus_with_helper();
    let desktop = FakeDesktop::default();
    let mut ui = Frontend::start_with(&bus, desktop.desktop(true), None);
    ui.connected();
    protection(&mut ui, Protection::Protected);
    desktop.hear(Heard::MenuChosen("pause:15".to_owned()));
    protection(&mut ui, Protection::Paused);

    let from = desktop.shown().len();
    let keyboard = bus
        .fake
        .plug(PluggedDevice::new(0x1234, 0x0001, "Other keyboard"));
    let stick = bus.fake.plug(stick());
    let told = note(&mut ui, &desktop, from, &device_key(keyboard));
    assert_eq!(
        told,
        Note {
            title: "Input device allowed while Paused".to_owned(),
            body: "“Other keyboard” (Keyboard), in port 1-1\n\nUSBGuard is Paused, so a device that no rule matches was allowed. A device that types can take control of this computer: block it unless you plugged it in yourself.".to_owned(),
            icon: "input-keyboard".to_owned(),
            actions: vec![button("always", "Allow always…"), button("block", "Block")],
            urgent: true,
        }
    );
    handle_of(&mut ui, "Cruzer");
    ui.run_for(Duration::from_millis(100));
    assert!(
        !notes(&desktop, from)
            .iter()
            .any(|(key, _)| *key == device_key(stick)),
        "a device that does not type waits for the end"
    );

    // the Helper ends it: each device with Block and Allow always, blocked after a minute
    let from = desktop.shown().len();
    ui.set_now(START + 60);
    futures_executor::block_on(bus.root_helper().end()).unwrap();
    ui.state_changed.unbounded_send(()).unwrap();
    assert_eq!(
        note(&mut ui, &desktop, from, "paused-ended"),
        Note {
            title: "Paused has ended".to_owned(),
            body: "Devices that no rule matches are blocked again.\n\n2 devices were allowed while it was on. They are blocked in a minute, except those you choose Allow always for.".to_owned(),
            icon: "security-high".to_owned(),
            actions: Vec::new(),
            urgent: false,
        }
    );
    let each = note(&mut ui, &desktop, from, &device_key(stick));
    assert_eq!(
        each,
        Note {
            title: "Device allowed while Paused".to_owned(),
            body: "“Cruzer” (Storage), in port 1-1".to_owned(),
            icon: "drive-removable-media-usb".to_owned(),
            actions: vec![button("block", "Block"), button("always", "Allow always…")],
            urgent: false,
        }
    );
    assert!(note(&mut ui, &desktop, from, &device_key(keyboard)).urgent);

    // the grace period is over: both are blocked, and the list says so
    let from = desktop.shown().len();
    ui.set_now(START + 2 * 60 + 1);
    assert_eq!(
        note(&mut ui, &desktop, from, "let-in-blocked"),
        Note {
            title: "Devices allowed while Paused are blocked".to_owned(),
            body: "“Other keyboard” (Keyboard), in port 1-1\n“Cruzer” (Storage), in port 1-1"
                .to_owned(),
            icon: "security-high".to_owned(),
            actions: Vec::new(),
            urgent: false,
        }
    );
    let withdrawn: Vec<Shown> = desktop
        .shown()
        .into_iter()
        .skip(from)
        .filter(|shown| matches!(shown, Shown::Withdrawn(_)))
        .collect();
    assert_eq!(
        withdrawn,
        [
            Shown::Withdrawn(device_key(keyboard)),
            Shown::Withdrawn(device_key(stick))
        ]
    );
}

#[test]
fn the_only_keyboard_let_in_is_kept_and_the_user_is_told() {
    // no keyboard or mouse but the one Paused lets in
    let bus = FakeBus::new(true, true);
    bus.bus().helper = Some(true);
    bus.held.lock().unwrap().now = START;
    let desktop = FakeDesktop::default();
    let mut ui = Frontend::start_with(&bus, desktop.desktop(true), None);
    ui.connected();
    protection(&mut ui, Protection::Protected);
    ui.session.pause(5);
    protection(&mut ui, Protection::Paused);
    let keyboard = bus
        .fake
        .plug(PluggedDevice::new(0x1234, 0x0001, "Keyboard"));
    handle_of(&mut ui, "Keyboard");
    futures_executor::block_on(bus.root_helper().end()).unwrap();
    ui.state_changed.unbounded_send(()).unwrap();
    note(&mut ui, &desktop, 0, "paused-ended");
    let from = desktop.shown().len();
    ui.set_now(START + 61);
    let kept = wait_for(
        &mut ui,
        &desktop,
        from,
        "the keyboard kept",
        |shown| match shown {
            Shown::Notification(key, note) if *key == device_key(keyboard) => Some(note.clone()),
            _ => None,
        },
    );
    assert_eq!(
        kept,
        Note {
            title: "Device allowed while Paused stays allowed".to_owned(),
            body: "“Keyboard” (Keyboard), in port 1-1\n\nIt was not blocked because it is the only keyboard or mouse that works. If you did not plug it in yourself, unplug it.".to_owned(),
            icon: "input-keyboard".to_owned(),
            actions: vec![button("block", "Block"), button("always", "Allow always…")],
            urgent: true,
        }
    );
    assert!(
        !notes(&desktop, from)
            .iter()
            .any(|(key, _)| key == "let-in-blocked")
    );
}

#[test]
fn the_devices_blocked_while_the_screen_was_locked_are_listed_when_it_unlocks() {
    let dir = std::env::temp_dir().join(format!(
        "usbguard-gui-session-unlocked-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let settings = dir.join("settings.toml");
    std::fs::write(&settings, "version = 1\nlock-on-screen-lock = true\n").unwrap();
    let bus = bus_with_helper();
    let desktop = FakeDesktop::default();
    let mut ui = Frontend::start_with(&bus, desktop.desktop(true), Some(settings));
    ui.connected();
    protection(&mut ui, Protection::Protected);
    desktop.hear(Heard::ScreenLocked(true));
    protection(&mut ui, Protection::Locked);
    let stick = bus.fake.plug(stick());
    let locked = note(&mut ui, &desktop, 0, &device_key(stick));
    assert_eq!(locked.actions, []);

    let from = desktop.shown().len();
    desktop.hear(Heard::ScreenLocked(false));
    assert_eq!(
        note(&mut ui, &desktop, from, "unlocked"),
        Note {
            title: "1 device was blocked while the screen was locked".to_owned(),
            body: "“Cruzer” (Storage), in port 1-1".to_owned(),
            icon: "object-locked".to_owned(),
            actions: Vec::new(),
            urgent: false,
        }
    );
    let again = note(&mut ui, &desktop, from, &device_key(stick));
    assert_eq!(again.title, "USB device blocked");
    assert_eq!(again.actions.len(), 3, "the buttons are back");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_frontend_without_a_status_icon_is_told_a_change_of_state_by_a_notification() {
    let bus = bus_with_helper();
    let desktop = FakeDesktop::default();
    let mut ui = Frontend::launch(
        &bus,
        desktop.desktop(false),
        None,
        Launch {
            without_icon: true,
            ..Launch::default()
        },
    );
    ui.connected();
    protection(&mut ui, Protection::Protected);
    ui.run_for(Duration::from_millis(100));
    assert_eq!(notes(&desktop, 0), [], "the first state is no news");
    ui.session.protect(Wanted::Locked, false, false);
    protection(&mut ui, Protection::Locked);
    assert_eq!(
        note(&mut ui, &desktop, 0, "protection"),
        Note {
            title: "USBGuard GUI: Locked".to_owned(),
            body: "Every device plugged in from now on is blocked. Devices already connected keep working.".to_owned(),
            icon: "object-locked".to_owned(),
            actions: Vec::new(),
            urgent: false,
        }
    );
}

#[test]
fn a_frontend_with_a_status_icon_shows_a_change_of_state_on_it_only() {
    let bus = bus_with_helper();
    let desktop = FakeDesktop::default();
    let mut ui = Frontend::start_with(&bus, desktop.desktop(true), None);
    ui.connected();
    protection(&mut ui, Protection::Protected);
    ui.session.protect(Wanted::Locked, false, false);
    protection(&mut ui, Protection::Locked);
    icon(&mut ui, &desktop, 0, |look, _| look.icon == "object-locked");
    assert_eq!(notes(&desktop, 0), []);
}

#[test]
fn a_paused_that_ended_while_no_frontend_ran_is_reconciled_once_at_the_next_start() {
    let bus = bus_with_helper();
    let stick = {
        let mut ui = Frontend::start(&bus);
        ui.connected();
        protection(&mut ui, Protection::Protected);
        ui.session.pause(5);
        protection(&mut ui, Protection::Paused);
        let stick = bus.fake.plug(stick());
        handle_of(&mut ui, "Cruzer");
        stick
    };
    // nobody runs when the Helper ends it
    ui_free_end(&bus);

    let desktop = FakeDesktop::default();
    let mut ui = Frontend::start_with(&bus, desktop.desktop(true), None);
    ui.connected();
    assert_eq!(
        note(&mut ui, &desktop, 0, "paused-ended"),
        Note {
            title: "Paused has ended".to_owned(),
            body: "Paused ended while the app was not running. Devices that no rule matches are blocked again.\n\n1 device was allowed while it was on. It is blocked in a minute unless you choose Allow always for it.".to_owned(),
            icon: "security-high".to_owned(),
            actions: Vec::new(),
            urgent: true,
        }
    );
    // counted from the notification
    let from = desktop.shown().len();
    ui.set_now(START + 20 * 60 + 61);
    note(&mut ui, &desktop, from, "let-in-blocked");
    ui.settle("the hold settled", || {
        bus.held.lock().unwrap().state.hold.is_none()
    });
    drop(ui);

    // once
    let desktop = FakeDesktop::default();
    let mut ui = Frontend::start_with(&bus, desktop.desktop(true), None);
    ui.connected();
    ui.run_for(Duration::from_millis(200));
    assert_eq!(notes(&desktop, 0), []);
    let _ = stick;
}

/// The Helper ends Paused at its deadline while no frontend runs.
fn ui_free_end(bus: &FakeBus) {
    bus.held.lock().unwrap().now = START + 20 * 60;
    futures_executor::block_on(bus.root_helper().end()).unwrap();
}

#[test]
fn only_the_app_that_runs_the_background_part_tells_and_blocks() {
    let bus = bus_with_helper();
    {
        let mut ui = Frontend::start(&bus);
        ui.connected();
        protection(&mut ui, Protection::Protected);
        ui.session.pause(5);
        protection(&mut ui, Protection::Paused);
        let _stick = bus.fake.plug(stick());
        handle_of(&mut ui, "Cruzer");
    }
    ui_free_end(&bus);

    // another app holds the background name: this one shows its window only
    let desktop = FakeDesktop::default();
    let mut ui = Frontend::launch(
        &bus,
        desktop.desktop(true),
        None,
        Launch {
            queued: true,
            ..Launch::default()
        },
    );
    ui.connected();
    let _keyboard = bus
        .fake
        .plug(PluggedDevice::new(0x1234, 0x0001, "Other keyboard"));
    handle_of(&mut ui, "Other keyboard");
    ui.set_now(START + 30 * 60);
    ui.run_for(Duration::from_millis(200));
    assert_eq!(desktop.shown(), []);
    assert!(
        bus.held.lock().unwrap().state.hold.is_some(),
        "the ended hold is left for the app that runs the background part"
    );

    // it takes the background part over: the icon shows the state, and the ended hold is dealt with
    desktop.hear(Heard::BackgroundAcquired);
    icon(&mut ui, &desktop, 0, |look, _| look.icon == "security-high");
    let shown = note(&mut ui, &desktop, 0, "paused-ended");
    assert!(shown.urgent, "nobody saw it end");
    let from = desktop.shown().len();
    ui.set_now(START + 31 * 60 + 1);
    note(&mut ui, &desktop, from, "let-in-blocked");
}
