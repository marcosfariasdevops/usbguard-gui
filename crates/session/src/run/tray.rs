//! The status icon (ADR 0008, ADR 0024): the state it shows, its look and its menu, made from the
//! session's own values in the frontend's words, and what a chosen item does. A frontend that runs
//! in the background without a status icon is told a change of the state by a notification instead.

use usbguard_gui_core::daemon::{DeviceHandle, Error};
use usbguard_gui_core::desktop::{Look, MenuItem};
use usbguard_gui_core::protection::{self, PAUSE_CHOICES, Protection, Wanted};
use usbguard_gui_core::text::Message;

use super::Inner;
use crate::DeviceChoice;
use crate::desktop::Note;

/// The key of the notification that tells a change of the state when no status icon shows it.
const STATE_KEY: &str = "protection";

/// What the status icon shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shown {
    Protection(Protection),
    /// A change of state failed, or the Helper could not end Paused: an error, never Protected.
    Failed,
    /// Not connected, or the state is not known yet.
    NotConnected,
}

impl Shown {
    const fn icon(self) -> &'static str {
        match self {
            Self::Protection(Protection::Protected) => "security-high",
            Self::Protection(Protection::Locked) => "object-locked",
            Self::Protection(Protection::Paused) => "security-low",
            Self::Protection(Protection::Custom) => "security-medium",
            Self::Failed => "dialog-error",
            Self::NotConnected => "dialog-warning",
        }
    }

    /// The state's name; `left` is how long Paused has left in words, or empty.
    fn name(self, left: &str) -> Message {
        match self {
            Self::Protection(protection) => Message::ProtectionName {
                protection,
                left: left.to_owned(),
            },
            Self::Failed => Message::ProtectionFailed,
            Self::NotConnected => Message::ProtectionNotConnected,
        }
    }

    /// What the state means, for the tooltip.
    fn hint(self, left: &str) -> Message {
        match self {
            Self::Protection(protection) => Message::ProtectionHint {
                protection,
                left: left.to_owned(),
            },
            Self::Failed => Message::ProtectionEndFailedHint,
            Self::NotConnected => Message::ProtectionNotConnectedHint,
        }
    }
}

/// What the session keeps of the status icon.
#[derive(Default)]
pub struct Tray {
    /// Why the last attempt to turn protection back on failed. While it is set the icon shows an
    /// error, until a later change succeeds.
    failure: Option<Message>,
    /// What the status icon was last asked to show.
    shown: Option<(Look, Vec<MenuItem>)>,
    /// The state last shown, once the first one is known: a change of it is told by a notification
    /// where no status icon shows it.
    state: Option<Shown>,
    /// The status last shown where the desktop lists the apps that run in the background.
    status: Option<String>,
}

impl Tray {
    /// The state is not what failed any more: a change succeeded, or the daemon was reached again.
    pub fn recovered(&mut self) {
        self.failure = None;
    }

    /// This app took over the background part: the status icon it puts up shows the state now.
    pub fn taken_over(&mut self) {
        self.shown = None;
        self.status = None;
    }
}

/// An item of the status icon's menu that does something when chosen.
fn item(key: &str, label: String, icon: &str) -> MenuItem {
    MenuItem {
        key: key.to_owned(),
        label,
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
        ..item("", String::new(), "")
    }
}

impl Inner {
    /// What the status icon shows now.
    fn tray_shown(&self) -> Shown {
        let view = self.shown.as_ref();
        if !self.connected {
            return Shown::NotConnected;
        }
        if self.outside.tray.failure.is_some() || view.is_some_and(|view| view.end_failed) {
            return Shown::Failed;
        }
        view.and_then(|view| view.shown)
            .map_or(Shown::NotConnected, Shown::Protection)
    }

    /// How long Paused has left, in words; empty unless it is Paused with a deadline.
    fn paused_left(&self) -> String {
        self.shown
            .as_ref()
            .and_then(crate::ProtectionView::left)
            .map_or_else(String::new, |left| self.say(&left))
    }

    fn tray_look(&self, shown: Shown, left: &str) -> Look {
        let tooltip = match (&self.outside.tray.failure, shown) {
            (Some(failure), Shown::Failed) => self.say(failure),
            _ => self.say(&shown.hint(left)),
        };
        Look {
            icon: shown.icon().to_owned(),
            title: self.say(&Message::TrayTitle {
                state: Box::new(shown.name(left)),
            }),
            tooltip,
            attention: matches!(shown, Shown::Protection(Protection::Paused) | Shown::Failed),
        }
    }

    /// The menu: Open, the protection states, the devices with their state, Quit.
    fn tray_menu(&self, left: &str) -> Vec<MenuItem> {
        let view = self.shown.as_ref();
        let now = view.and_then(|view| view.shown);
        let connected = self.connected;
        let state = |wanted: Wanted, protection: Protection, icon: &str| MenuItem {
            checked: Some(now == Some(protection)),
            enabled: connected && now != Some(protection),
            ..item(
                match wanted {
                    Wanted::Protected => "protected",
                    _ => "locked",
                },
                self.say(&Message::MenuProtection(wanted)),
                icon,
            )
        };
        let mut protected = state(Wanted::Protected, Protection::Protected, "");
        // a baseline that allows unknown devices has no Protected state to reach
        protected.enabled &= view.is_some_and(|view| view.baseline_guarded);
        let mut items = vec![
            item("open", self.say(&Message::MenuOpen), "window"),
            separator(),
            protected,
            state(Wanted::Locked, Protection::Locked, ""),
        ];
        if let Some(current @ (Protection::Paused | Protection::Custom)) = now {
            items.push(MenuItem {
                checked: Some(true),
                enabled: false,
                ..item("", self.say(&Shown::Protection(current).name(left)), "")
            });
        } else {
            // the Helper starts and ends Paused: offered whenever it can (ADR 0025)
            items.push(MenuItem {
                enabled: connected && view.is_some_and(|view| view.can_pause),
                children: PAUSE_CHOICES
                    .iter()
                    .map(|minutes| {
                        item(
                            &format!("pause:{minutes}"),
                            self.say(&Message::MenuPauseFor { minutes: *minutes }),
                            "",
                        )
                    })
                    .collect(),
                ..item(
                    "",
                    self.say(&Message::MenuProtection(Wanted::Paused)),
                    "security-low",
                )
            });
        }
        let devices: Vec<MenuItem> = self
            .rows
            .iter()
            .map(|row| {
                let device = if row.label().is_empty() {
                    self.say(&Message::DeviceWithoutName)
                } else {
                    row.label().to_owned()
                };
                item(
                    &format!("device:{}", row.handle.0),
                    self.say(&Message::MenuDevice {
                        device,
                        state: row.state,
                    }),
                    "",
                )
            })
            .collect();
        items.extend([
            separator(),
            MenuItem {
                enabled: !devices.is_empty(),
                children: devices,
                ..item(
                    "",
                    self.say(&Message::MenuDevices),
                    "drive-removable-media-usb",
                )
            },
            separator(),
            item("quit", self.say(&Message::MenuQuit), "application-exit"),
        ]);
        items
    }

    /// Shows the status icon as the session's values say, when that changed; where no status icon
    /// shows it, a change of the state is told by a notification.
    pub(super) fn show_tray(&mut self) {
        let shown = self.tray_shown();
        let left = self.paused_left();
        let look = self.tray_look(shown, &left);
        self.tell_state(shown, &look);
        self.show_status(shown);
        let menu = self.tray_menu(&left);
        if self.outside.tray.shown.as_ref() == Some(&(look.clone(), menu.clone())) {
            return;
        }
        self.outside.tray.shown = Some((look.clone(), menu.clone()));
        self.show_status_icon(look, menu);
    }

    /// The state's name as the status of the app that runs in the background, when it changed
    /// (ADR 0033). The time Paused has left is not in it: a status is not rewritten every minute.
    fn show_status(&mut self, shown: Shown) {
        let status = self.say(&shown.name(""));
        if self.outside.tray.status.as_ref() == Some(&status) {
            return;
        }
        self.show_background_status(&status);
        self.outside.tray.status = Some(status);
    }

    /// A change of the state, by a notification, for an app that runs in the background without a
    /// status icon (#227). The first state known is no news.
    fn tell_state(&mut self, shown: Shown, look: &Look) {
        let before = self.outside.tray.state;
        if before == Some(shown) || (before.is_none() && shown == Shown::NotConnected) {
            return;
        }
        self.outside.tray.state = Some(shown);
        if before.is_none() || !self.outside.window.tells_state() {
            return;
        }
        self.notify(
            STATE_KEY,
            Note {
                title: look.title.clone(),
                body: look.tooltip.clone(),
                icon: look.icon.clone(),
                actions: Vec::new(),
                urgent: false,
            },
        );
    }

    /// A change of state ended: one that turned protection back on clears the failure, one that
    /// could not keeps the error on the icon until a later one succeeds. Paused is not turning it
    /// back on.
    pub(super) fn protect_ended(&mut self, wanted: Wanted, outcome: &protection::Outcome) {
        if wanted == Wanted::Paused {
            return;
        }
        let why = match outcome {
            protection::Outcome::Done => {
                self.outside.tray.recovered();
                return;
            }
            protection::Outcome::NoHelper => self.say(&Message::HelperMissing),
            protection::Outcome::Failed(error) if !matches!(error, Error::NotAuthorized) => {
                Message::explain(error)
            }
            _ => return,
        };
        self.outside.tray.failure = Some(Message::ProtectionNotRestored { why });
    }

    /// An item of the status icon's menu was chosen, by its key.
    pub(super) fn menu_chosen(&mut self, key: &str) {
        match key {
            "open" => {
                let order = self.outside.window.toggle();
                self.order(order);
            }
            "quit" => {
                let order = self.outside.window.quit();
                self.order(order);
            }
            "protected" => self.protect(Wanted::Protected, false, false),
            "locked" => self.protect(Wanted::Locked, false, false),
            _ => {
                if let Some(minutes) = key.strip_prefix("pause:").and_then(|m| m.parse().ok()) {
                    self.pause(minutes);
                } else if let Some(handle) =
                    key.strip_prefix("device:").and_then(|h| h.parse().ok())
                {
                    self.choose(DeviceHandle(handle), DeviceChoice::Show);
                } else {
                    log::warn!("unknown menu item chosen: {key}");
                }
            }
        }
    }
}
