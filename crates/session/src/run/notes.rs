//! The notifications (ADR 0008, ADR 0011): which event gives which notification and with which
//! buttons, what each one described, and what a chosen button does.
//!
//! A device's notification is keyed by its handle, which the daemon gives again to another device
//! once the first leaves, so each one remembers the label and port it described: one whose device
//! left is withdrawn, and a click on one that is stale (the desktop may still deliver it) acts on
//! nothing and says so. Device strings come from the
//! device and are attacker-controlled: they arrive cleaned and cut in the rows, a frontend shows them
//! as plain text, and the serial is never shown.

use std::collections::{HashMap, HashSet};

use usbguard_gui_core::daemon::DeviceHandle;
use usbguard_gui_core::devices::{Action, Kind, Outcome, Row};
use usbguard_gui_core::keeper::LetIn;
use usbguard_gui_core::text::{DeviceButton, Message};

use super::Inner;
use crate::DeviceChoice;
use crate::desktop::{Note, NoteAction};
use crate::window::{DeviceAsk, Order};

/// What a device's notification described, and the notification itself, to show again.
struct Described {
    label: String,
    port: String,
    note: Note,
    /// Withdrawn because its device left; kept to answer a click that comes all the same.
    withdrawn: bool,
}

/// The notifications the session keeps track of.
#[derive(Default)]
pub struct Notes {
    /// The notifications of devices shown now, by handle.
    shown: HashMap<DeviceHandle, Described>,
    /// Devices acted on from a notification: a failure is told by a notification of its own while
    /// the window is out of sight.
    acting: HashSet<DeviceHandle>,
}

fn device_key(handle: DeviceHandle) -> String {
    format!("device-{}", handle.0)
}

fn result_key(handle: DeviceHandle) -> String {
    format!("result-{}", handle.0)
}

const fn button_key(button: DeviceButton) -> &'static str {
    match button {
        DeviceButton::Allow => "allow",
        DeviceButton::AllowAlways => "always",
        DeviceButton::Block => "block",
    }
}

fn kind_of(row: &Row) -> Kind {
    row.kinds.first().copied().unwrap_or(Kind::Other)
}

fn device_icon(row: &Row) -> &'static str {
    if kind_of(row) == Kind::Keyboard {
        "input-keyboard"
    } else {
        "drive-removable-media-usb"
    }
}

/// A notification with no buttons.
pub(super) fn plain(title: String, body: String, icon: &str) -> Note {
    Note {
        title,
        body,
        icon: icon.to_owned(),
        actions: Vec::new(),
        urgent: false,
    }
}

impl Inner {
    fn row(&self, handle: DeviceHandle) -> Option<&Row> {
        self.rows.iter().find(|row| row.handle == handle)
    }

    /// How a sentence names a device with this label.
    fn device_name(&self, label: &str) -> String {
        if label.is_empty() {
            self.say(&Message::DeviceWithoutName)
        } else {
            label.to_owned()
        }
    }

    /// What a notification says of a device: its name, maker, kind and port.
    fn describe(&self, row: &Row) -> Message {
        Message::NoteDevice {
            device: self.device_name(row.label()),
            vendor: row.vendor.clone(),
            kind: kind_of(row),
            port: row.port.clone(),
        }
    }

    /// The buttons of a device's notification: none while the screen is locked, as nobody chooses
    /// then and the buttons would act from the lock screen.
    fn buttons(&self, buttons: &[DeviceButton]) -> Vec<NoteAction> {
        if self.outside.screen_locked() {
            return Vec::new();
        }
        buttons
            .iter()
            .map(|button| NoteAction {
                key: button_key(*button).to_owned(),
                label: self.say(&Message::NoteButton(*button)),
            })
            .collect()
    }

    /// Shows the notification of a device and remembers what it described.
    fn notify_device(&mut self, row: &Row, note: Note) {
        if !self.runs_background() {
            return;
        }
        self.outside.notes.shown.insert(
            row.handle,
            Described {
                label: row.label().to_owned(),
                port: row.port.clone(),
                note: note.clone(),
                withdrawn: false,
            },
        );
        self.notify(&device_key(row.handle), note);
    }

    fn withdraw_device(&mut self, handle: DeviceHandle) {
        self.withdraw(&device_key(handle));
        self.outside.notes.shown.remove(&handle);
    }

    /// Whether the device `handle` is still the one a notification described.
    fn same_device(&self, handle: DeviceHandle, label: &str, port: &str) -> bool {
        self.row(handle)
            .is_some_and(|row| row.label() == label && row.port == port)
    }

    /// Withdraws the notifications of the devices that left, or whose handle another device has now.
    pub(super) fn reconcile_notes(&mut self) {
        let stale: Vec<DeviceHandle> = self
            .outside
            .notes
            .shown
            .iter()
            .filter(|(handle, was)| {
                !was.withdrawn && !self.same_device(**handle, &was.label, &was.port)
            })
            .map(|(handle, _)| *handle)
            .collect();
        for handle in stale {
            self.withdraw(&device_key(handle));
            if let Some(was) = self.outside.notes.shown.get_mut(&handle) {
                was.withdrawn = true;
            }
        }
    }

    /// After a restart of the daemon the handles start again: none of the notifications is true.
    /// What each described is kept, so that a click the desktop delivers late is checked against
    /// the device that has the handle now.
    pub(super) fn withdraw_notes(&mut self) {
        let shown: Vec<DeviceHandle> = self
            .outside
            .notes
            .shown
            .iter()
            .filter(|(_, was)| !was.withdrawn)
            .map(|(handle, _)| *handle)
            .collect();
        for handle in shown {
            self.withdraw(&device_key(handle));
            if let Some(was) = self.outside.notes.shown.get_mut(&handle) {
                was.withdrawn = true;
            }
        }
    }

    /// A device was plugged in and blocked: Allow, Allow always and Block. A second keyboard is
    /// urgent and says why.
    pub(super) fn note_blocked(&mut self, handle: DeviceHandle, second_keyboard: bool) {
        let Some(row) = self.row(handle).cloned() else {
            return;
        };
        let device = self.describe(&row);
        let body = if second_keyboard {
            Message::NoteSecondKeyboard {
                device: Box::new(device),
            }
        } else {
            device
        };
        let note = Note {
            title: self.say(&Message::NoteBlockedTitle { second_keyboard }),
            body: self.say(&body),
            icon: device_icon(&row).to_owned(),
            actions: self.buttons(&[
                DeviceButton::Allow,
                DeviceButton::AllowAlways,
                DeviceButton::Block,
            ]),
            urgent: second_keyboard,
        };
        self.notify_device(&row, note);
    }

    /// A device plugged in while Paused was let in. One that types is the risk Paused opens, so it
    /// is told at once; the others are listed when Paused ends.
    pub(super) fn note_let_in(&mut self, handle: DeviceHandle) {
        let Some(row) = self.row(handle).cloned().filter(|row| row.input) else {
            return;
        };
        let note = Note {
            title: self.say(&Message::NoteLetInTitle),
            body: self.say(&Message::NoteLetIn {
                device: Box::new(self.describe(&row)),
            }),
            icon: device_icon(&row).to_owned(),
            actions: self.buttons(&[DeviceButton::AllowAlways, DeviceButton::Block]),
            urgent: true,
        };
        self.notify_device(&row, note);
    }

    /// Paused is over: says so, and lists the devices it let in that are still allowed, each with
    /// Block and Allow always. `late`: nobody saw it end. `block_at`: when those no rule allows
    /// are blocked, if they are.
    pub(super) fn note_paused_ended(
        &mut self,
        late: bool,
        let_in: &[DeviceHandle],
        block_at: Option<u64>,
    ) {
        let devices: Vec<Row> = let_in
            .iter()
            .filter_map(|handle| self.row(*handle))
            .filter(|row| row.state == usbguard_gui_core::daemon::DeviceTarget::Allow)
            .cloned()
            .collect();
        let ended = Message::PausedEnded { late };
        let body = if devices.is_empty() {
            ended
        } else {
            Message::NoteParagraphs {
                first: Box::new(ended),
                second: Box::new(Message::NoteLetInCount {
                    count: devices.len(),
                    blocked_soon: block_at.is_some(),
                }),
            }
        };
        let note = Note {
            urgent: late,
            ..plain(
                self.say(&Message::NotePausedEndedTitle),
                self.say(&body),
                "security-high",
            )
        };
        self.notify("paused-ended", note);
        for row in devices {
            let note = Note {
                title: self.say(&Message::NoteLetInDeviceTitle),
                body: self.say(&self.describe(&row)),
                icon: device_icon(&row).to_owned(),
                actions: self.buttons(&[DeviceButton::Block, DeviceButton::AllowAlways]),
                urgent: row.input,
            };
            self.notify_device(&row, note);
        }
    }

    /// The grace period after Paused is over: says which devices it let in are blocked now, and
    /// which could not be.
    pub(super) fn note_let_in_blocked(&mut self, results: &[(DeviceHandle, LetIn)]) {
        let mut blocked = Vec::new();
        for (handle, result) in results {
            let row = self.row(*handle).cloned();
            let device = row.as_ref().map(|row| self.describe(row));
            match (result, row, device) {
                (LetIn::Blocked, _, device) => {
                    self.withdraw_device(*handle);
                    blocked.extend(device.map(|device| self.say(&device)));
                }
                (LetIn::LastInput, Some(row), Some(device)) => {
                    let note = Note {
                        title: self.say(&Message::NoteKeptTitle),
                        body: self.say(&Message::NoteKept {
                            device: Box::new(device),
                        }),
                        icon: if kind_of(&row) == Kind::Keyboard {
                            "input-keyboard"
                        } else {
                            "input-mouse"
                        }
                        .to_owned(),
                        actions: self.buttons(&[DeviceButton::Block, DeviceButton::AllowAlways]),
                        urgent: true,
                    };
                    self.notify_device(&row, note);
                }
                (LetIn::Failed(error), Some(row), Some(device)) => {
                    log::warn!(
                        "a device Paused let in was not blocked: {}",
                        error.for_log()
                    );
                    let note = Note {
                        title: self.say(&Message::NoteNotBlockedTitle),
                        body: self.say(&Message::NoteNotBlocked {
                            device: Box::new(device),
                            detail: Message::explain(error),
                        }),
                        icon: "dialog-error".to_owned(),
                        actions: self.buttons(&[DeviceButton::Block, DeviceButton::AllowAlways]),
                        urgent: true,
                    };
                    self.notify_device(&row, note);
                }
                // gone, blocked already, or allowed by a rule now: nothing to say
                _ => {}
            }
        }
        if !blocked.is_empty() {
            let note = plain(
                self.say(&Message::NoteLetInBlockedTitle {
                    count: blocked.len(),
                }),
                blocked.join("\n"),
                "security-high",
            );
            self.notify("let-in-blocked", note);
        }
    }

    /// The screen unlocked and the Locked it brought is over: lists what was blocked meanwhile, and
    /// shows each device again, now with its buttons.
    pub(super) fn note_unlocked(&mut self, blocked: &[DeviceHandle]) {
        let devices: Vec<Row> = blocked
            .iter()
            .filter_map(|handle| self.row(*handle))
            .filter(|row| row.state == usbguard_gui_core::daemon::DeviceTarget::Block)
            .cloned()
            .collect();
        if devices.is_empty() {
            return;
        }
        let body = devices
            .iter()
            .map(|row| self.say(&self.describe(row)))
            .collect::<Vec<_>>()
            .join("\n");
        let note = plain(
            self.say(&Message::NoteUnlockedTitle {
                count: devices.len(),
            }),
            body,
            "object-locked",
        );
        self.notify("unlocked", note);
        for row in devices {
            self.note_blocked(row.handle, false);
        }
    }

    /// A device request ended: one asked for from a notification that failed while the window is
    /// out of sight gets a notification of its own. `row` is the device as it was asked for.
    pub(super) fn note_finished(
        &mut self,
        handle: DeviceHandle,
        outcome: &Outcome,
        row: Option<&Row>,
    ) {
        if matches!(outcome, Outcome::Busy) {
            // an action that was dropped: the running one for this handle may still fail
            return;
        }
        if !self.outside.notes.acting.remove(&handle) || self.outside.window.on_screen() {
            return;
        }
        let device = self.device_name(row.map_or("", Row::label));
        // done says nothing, and for a lock-out warning the window asks
        let Some(text) = Message::device_outcome(&device, outcome) else {
            return;
        };
        let note = plain(
            self.say(&Message::NoteNotChangedTitle),
            self.say(&text),
            "dialog-error",
        );
        self.notify(&result_key(handle), note);
    }

    /// A notification's button (or its body, as `default`) was chosen.
    pub(super) fn note_action(&mut self, key: &str, action: &str) {
        let Some(handle) = key
            .strip_prefix("device-")
            .and_then(|handle| handle.parse().ok())
            .map(DeviceHandle)
        else {
            return;
        };
        let choice = match action {
            "allow" => DeviceChoice::Allow,
            "block" => DeviceChoice::Block,
            "always" => DeviceChoice::AllowAlways,
            _ => DeviceChoice::Show,
        };
        if choice != DeviceChoice::Show && self.busy {
            // the notification stays, to be tried again: the desktop closed it with the click
            if let Some(was) = self
                .outside
                .notes
                .shown
                .get(&handle)
                .filter(|was| !was.withdrawn)
            {
                let note = was.note.clone();
                self.notify(key, note);
            }
            let note = plain(
                self.say(&Message::NoteNotChangedTitle),
                self.say(&Message::NoteBusy),
                "dialog-password",
            );
            self.notify("busy", note);
            return;
        }
        self.withdraw(key);
        if let Some(was) = self.outside.notes.shown.remove(&handle)
            && !self.same_device(handle, &was.label, &was.port)
        {
            // the device this was about is gone and the handle is another device's now
            let gone = Message::DeviceGone {
                device: self.device_name(&was.label),
            };
            let note = plain(
                self.say(&Message::NoteNotChangedTitle),
                self.say(&gone),
                "dialog-error",
            );
            self.notify(&result_key(handle), note);
            return;
        }
        if self.row(handle).is_some() && matches!(choice, DeviceChoice::Allow | DeviceChoice::Block)
        {
            self.outside.notes.acting.insert(handle);
        }
        self.choose(handle, choice);
    }

    /// What Allow, Block, Allow always and Show do for a device chosen outside its row, and when the
    /// window is needed: to look at the device, for Allow always's question, or to say that another
    /// change waits for its password.
    pub(super) fn choose(&mut self, handle: DeviceHandle, choice: DeviceChoice) {
        if self.row(handle).is_none() || choice == DeviceChoice::Show {
            self.order(Order::ShowDevice {
                handle,
                ask: DeviceAsk::Look,
            });
            return;
        }
        if self.busy {
            // one change at a time: this one is not started, nor does it touch the running one
            self.order(Order::Say(Message::NoteBusy));
            return;
        }
        let action = match choice {
            DeviceChoice::Allow => Action::Allow,
            DeviceChoice::Block => Action::Block,
            DeviceChoice::AllowAlways | DeviceChoice::Show => {
                self.order(Order::ShowDevice {
                    handle,
                    ask: DeviceAsk::AllowAlways,
                });
                return;
            }
        };
        self.order(Order::ShowDevice {
            handle,
            ask: DeviceAsk::Nothing,
        });
        self.act(handle, action, false);
    }
}
