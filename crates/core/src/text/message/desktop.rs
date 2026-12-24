//! The tray menu and the notifications: what the status icon says and offers, and what the user is told outside the
//! window (ADR 0008, ADR 0011).

use super::super::{Entry, tr, trn};
use super::Message;
use crate::daemon::DeviceTarget;
use crate::desktop::action::Action;
use crate::devices::Kind;
use crate::protection::Wanted;

/// A button of a device's notification.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceButton {
    Allow,
    /// Allow always, which asks its question in the window first.
    AllowAlways,
    Block,
}

pub fn tray_title(state: &Message) -> Entry {
    tr(
        "@info:tooltip the title of the tray icon, {state} is the protection state",
        "USBGuard GUI: {state}",
    )
    .with("state", state.clone())
}

pub fn helper_missing() -> Entry {
    tr(
        "@info a clause that says why protection could not be turned back on",
        "the USBGuard GUI helper that turns protection back on without a password is missing or not allowed",
    )
}

pub fn protection_not_restored(why: &str) -> Entry {
    tr(
        "@info:tooltip {why} is why, in words",
        "Protection could not be turned back on: {why}",
    )
    .with("why", why)
}

pub fn menu_open() -> Entry {
    tr("@action:inmenu", "Open USBGuard GUI")
}

pub fn menu_protection(wanted: Wanted) -> Entry {
    match wanted {
        Wanted::Protected => tr("@action:inmenu protection state", "Protected"),
        Wanted::Locked => tr("@action:inmenu protection state", "Locked"),
        Wanted::Paused => tr("@action:inmenu protection state", "Paused"),
    }
}

pub fn menu_pause_for(minutes: u64) -> Entry {
    match minutes {
        5 => tr("@item:inmenu how long Paused lasts", "For 5 minutes"),
        60 => tr("@item:inmenu how long Paused lasts", "For 1 hour"),
        _ => tr("@item:inmenu how long Paused lasts", "For 15 minutes"),
    }
}

pub fn menu_devices() -> Entry {
    tr("@action:inmenu", "Devices")
}

pub fn menu_device(device: &str, state: DeviceTarget) -> Entry {
    tr(
        "@item:inmenu {device} is a device name, {state} its state",
        "{device} ({state})",
    )
    .with("device", device)
    .with("state", Message::DeviceState(state))
}

pub fn menu_quit() -> Entry {
    tr("@action:inmenu", "Quit")
}

/// The words are the ones in each packaged frontend's desktop file, which a launcher shows as they
/// are written there: header capitalization, as both desktops' guidelines ask of a menu item.
pub fn desktop_action(action: Action) -> Entry {
    match action {
        Action::Protect => tr(
            "@action:inmenu an action of the app's desktop file: back to Protected",
            "Protect",
        ),
        Action::Lock => tr(
            "@action:inmenu an action of the app's desktop file: change to Locked",
            "Lock",
        ),
        Action::Pause => tr(
            "@action:inmenu an action of the app's desktop file: change to Paused for 15 minutes",
            "Pause for 15 Minutes",
        ),
    }
}

pub fn note_action_failed_title() -> Entry {
    tr("@title:notification", "Protection not changed")
}

pub fn pause_unavailable() -> Entry {
    tr(
        "@info",
        "Paused needs the USBGuard GUI helper on a system with systemd.",
    )
}

pub fn action_state_unknown() -> Entry {
    tr(
        "@info why a launcher's action changed nothing",
        "The protection state was not known in time.",
    )
}

pub fn action_paused_already() -> Entry {
    tr(
        "@info why a launcher's Pause changed nothing",
        "Protection is Paused already.",
    )
}

pub fn action_pause_from_custom() -> Entry {
    tr(
        "@info why a launcher's Pause changed nothing",
        "Paused is not offered while the protection state is Custom.",
    )
}

/// How long Paused has left, short, for the state's name.
pub fn paused_time(minutes: u64) -> Entry {
    if minutes == 0 {
        tr(
            "@info how long Paused has left, beside the state's name",
            "ending now",
        )
    } else {
        tr("@info how long Paused has left, beside the state's name, {count} is a number of minutes", "{count} min")
            .with("count", minutes.to_string())
    }
}

pub fn paused_left(minutes: u64) -> Entry {
    if minutes == 0 {
        tr("@info", "Paused is ending now.")
    } else {
        trn(
            "@info {count} is a number of minutes",
            "Paused ends on its own in {count} minute.",
            "Paused ends on its own in {count} minutes.",
            minutes,
        )
    }
}

pub fn note_device(device: &str, vendor: &str, kind: Kind, port: &str) -> Entry {
    if vendor.is_empty() {
        tr(
            "@info {device} is a device name, {kind} the kind of device, {port} a port",
            "“{device}” ({kind}), in port {port}",
        )
    } else {
        tr(
            "@info {device} is a device name, {vendor} its maker, {kind} the kind of device, {port} a port",
            "“{device}” by {vendor} ({kind}), in port {port}",
        )
        .with("vendor", vendor)
    }
    .with("device", device)
    .with("kind", Message::DeviceKind(kind))
    .with("port", port)
}

pub fn note_paragraphs(first: &Message, second: &Message) -> Entry {
    tr(
        "@info {first} and {second} are two paragraphs",
        "{first}\n\n{second}",
    )
    .with("first", first.clone())
    .with("second", second.clone())
}

pub fn note_button(button: DeviceButton) -> Entry {
    match button {
        DeviceButton::Allow => tr("@action:button", "Allow"),
        DeviceButton::AllowAlways => tr("@action:button", "Allow always…"),
        DeviceButton::Block => tr("@action:button", "Block"),
    }
}

pub fn note_blocked_title(second_keyboard: bool) -> Entry {
    if second_keyboard {
        tr("@title:notification", "Second keyboard blocked")
    } else {
        tr("@title:notification", "USB device blocked")
    }
}

pub fn note_second_keyboard(device: &Message) -> Entry {
    tr(
        "@info {device} describes the device",
        "{device}\n\nIt says it is a keyboard, and a keyboard is already connected. A device that types can take control of this computer: allow it only if you plugged in a keyboard yourself.",
    )
    .with("device", device.clone())
}

pub fn note_let_in_title() -> Entry {
    tr("@title:notification", "Input device allowed while Paused")
}

pub fn note_let_in(device: &Message) -> Entry {
    tr(
        "@info {device} describes the device",
        "{device}\n\nUSBGuard is Paused, so a device that no rule matches was allowed. A device that types can take control of this computer: block it unless you plugged it in yourself.",
    )
    .with("device", device.clone())
}

pub fn note_paused_ended_title() -> Entry {
    tr("@title:notification", "Paused has ended")
}

pub fn note_let_in_count(count: usize, blocked_soon: bool) -> Entry {
    let count = u64::try_from(count).unwrap_or(u64::MAX);
    if blocked_soon {
        trn(
            "@info {count} is a number of devices",
            "{count} device was allowed while it was on. It is blocked in a minute unless you choose Allow always for it.",
            "{count} devices were allowed while it was on. They are blocked in a minute, except those you choose Allow always for.",
            count,
        )
    } else {
        trn(
            "@info {count} is a number of devices",
            "{count} device was allowed while it was on. It stays allowed until you block it.",
            "{count} devices were allowed while it was on. They stay allowed until you block them.",
            count,
        )
    }
}

pub fn note_let_in_device_title() -> Entry {
    tr("@title:notification", "Device allowed while Paused")
}

pub fn note_kept_title() -> Entry {
    tr(
        "@title:notification",
        "Device allowed while Paused stays allowed",
    )
}

pub fn note_kept(device: &Message) -> Entry {
    tr(
        "@info {device} describes the device",
        "{device}\n\nIt was not blocked because it is the only keyboard or mouse that works. If you did not plug it in yourself, unplug it.",
    )
    .with("device", device.clone())
}

pub fn note_not_blocked_title() -> Entry {
    tr(
        "@title:notification",
        "Device allowed while Paused was not blocked",
    )
}

pub fn note_not_blocked(device: &Message, detail: &str) -> Entry {
    tr(
        "@info {device} describes the device, {detail} the reason, a clause",
        "{device}\n\nIt stays allowed: {detail}",
    )
    .with("device", device.clone())
    .with("detail", detail)
}

pub fn note_let_in_blocked_title(count: usize) -> Entry {
    trn(
        "@title:notification {count} is a number of devices, which the English leaves out",
        "Device allowed while Paused is blocked",
        "Devices allowed while Paused are blocked",
        u64::try_from(count).unwrap_or(u64::MAX),
    )
}

pub fn note_unlocked_title(count: usize) -> Entry {
    trn(
        "@title:notification {count} is a number of devices",
        "{count} device was blocked while the screen was locked",
        "{count} devices were blocked while the screen was locked",
        u64::try_from(count).unwrap_or(u64::MAX),
    )
}

pub fn note_not_changed_title() -> Entry {
    tr("@title:notification", "Device not changed")
}

pub fn note_busy() -> Entry {
    tr(
        "@info",
        "Another change is waiting for the password. Try again when it is done.",
    )
}

/// One message of each of this file's variants, with values.
#[cfg(all(test, feature = "catalog"))]
pub fn samples() -> Vec<Message> {
    let device = || {
        Box::new(Message::NoteDevice {
            device: "Cruzer".into(),
            vendor: "SanDisk".into(),
            kind: Kind::Storage,
            port: "1-2".into(),
        })
    };
    let mut all = vec![
        Message::TrayTitle {
            state: Box::new(Message::ProtectionFailed),
        },
        Message::HelperMissing,
        Message::ProtectionNotRestored {
            why: "no reply".into(),
        },
        Message::MenuOpen,
        Message::MenuDevices,
        Message::MenuDevice {
            device: "Cruzer".into(),
            state: DeviceTarget::Block,
        },
        Message::MenuQuit,
        Message::DesktopAction(Action::Protect),
        Message::DesktopAction(Action::Lock),
        Message::DesktopAction(Action::Pause),
        Message::NoteActionFailedTitle,
        Message::PauseUnavailable,
        Message::ActionStateUnknown,
        Message::ActionPausedAlready,
        Message::ActionPauseFromCustom,
        Message::PausedTime { minutes: 0 },
        Message::PausedTime { minutes: 5 },
        Message::PausedLeft { minutes: 0 },
        Message::PausedLeft { minutes: 1 },
        Message::PausedLeft { minutes: 5 },
        Message::NoteDevice {
            device: "Cruzer".into(),
            vendor: String::new(),
            kind: Kind::Storage,
            port: "1-2".into(),
        },
        *device(),
        Message::NoteParagraphs {
            first: Box::new(Message::PausedEnded { late: false }),
            second: Box::new(Message::NoteLetInCount {
                count: 2,
                blocked_soon: true,
            }),
        },
        Message::NoteBlockedTitle {
            second_keyboard: true,
        },
        Message::NoteBlockedTitle {
            second_keyboard: false,
        },
        Message::NoteSecondKeyboard { device: device() },
        Message::NoteLetInTitle,
        Message::NoteLetIn { device: device() },
        Message::NotePausedEndedTitle,
        Message::NoteLetInCount {
            count: 1,
            blocked_soon: true,
        },
        Message::NoteLetInCount {
            count: 3,
            blocked_soon: false,
        },
        Message::NoteLetInDeviceTitle,
        Message::NoteKeptTitle,
        Message::NoteKept { device: device() },
        Message::NoteNotBlockedTitle,
        Message::NoteNotBlocked {
            device: device(),
            detail: "no reply".into(),
        },
        Message::NoteLetInBlockedTitle { count: 1 },
        Message::NoteLetInBlockedTitle { count: 2 },
        Message::NoteUnlockedTitle { count: 1 },
        Message::NoteUnlockedTitle { count: 4 },
        Message::NoteNotChangedTitle,
        Message::NoteBusy,
    ];
    all.extend([Wanted::Protected, Wanted::Locked, Wanted::Paused].map(Message::MenuProtection));
    all.extend([5, 15, 60].map(|minutes| Message::MenuPauseFor { minutes }));
    all.extend(
        [
            DeviceButton::Allow,
            DeviceButton::AllowAlways,
            DeviceButton::Block,
        ]
        .map(Message::NoteButton),
    );
    all
}
