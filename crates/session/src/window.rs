//! The window and the app's life (ADR 0008, ADR 0009, ADR 0024, ADR 0025): when the window shows
//! at the start, whether closing it keeps the app running, what Quit asks. The session decides and
//! tells the frontend what to do as an [`Order`]; the frontend reports what happened to its window.

use usbguard_gui_core::daemon::DeviceHandle;
use usbguard_gui_core::text::Message;

use crate::Launch;

/// How long an app started with the session to stay out of sight waits for a status icon before
/// it shows its window after all (ADR 0009).
pub const ICON_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

/// What the session tells the frontend to do with its window or with the app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Order {
    /// Show the window and bring it to the front.
    Show,
    /// Hide the window: the app keeps running in the background.
    Hide,
    /// Another launch asked for the window: show it and bring it to the front, presenting
    /// `token`, the activation token that launch was given, when there is one.
    Raise { token: Option<String> },
    /// Show the window and ask the user to confirm Quit, saying why it matters.
    ConfirmQuit(QuitReason),
    /// Quit now, with this exit code.
    Quit { code: i32 },
    /// Put the device `handle` before the user on the window's list of devices, for `ask`: a device
    /// chosen from a notification or the status icon's menu, or a device action from another page.
    /// `raise`: the window shows itself and comes to the front for it; otherwise it stays as it is.
    ShowDevice {
        handle: DeviceHandle,
        ask: DeviceAsk,
        raise: bool,
    },
    /// Say `Message` in passing in the window, where the user just did something.
    Say(Message),
}

impl Order {
    /// The order to put the device `handle` before the user for `ask`. The window is raised for a device to look
    /// at, which may be gone already, and for a question; a change the session makes by itself leaves it as it is.
    #[must_use]
    pub const fn show_device(handle: DeviceHandle, ask: DeviceAsk) -> Self {
        Self::ShowDevice {
            handle,
            ask,
            raise: !matches!(ask, DeviceAsk::Nothing),
        }
    }
}

/// What the window does with the device it puts before the user ([`Order::ShowDevice`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceAsk {
    /// Nothing more, and the window stays as it is: a change for the device starts now, and a
    /// question it may bring later (a lock-out warning) names the device.
    Nothing,
    /// Show the window with the device; it may be gone already.
    Look,
    /// Show the window and ask Allow always's question for the device.
    AllowAlways,
}

/// What the Quit dialog says beside the question.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QuitReason {
    /// Paused goes on after the app quits, and the Helper ends it in this many minutes (ADR 0025);
    /// `None` when Paused is not on.
    pub paused_minutes: Option<u64>,
    /// The pause continues after quitting the app and ends at logout.
    pub pause_until_logout: bool,
    /// This app runs the background part, so no notifications come once it quits; otherwise the
    /// app that holds the background name keeps sending them (ADR 0024).
    pub background: bool,
}

impl QuitReason {
    /// The words, from the shared catalog (ADR 0026).
    #[must_use]
    pub fn message(&self) -> Message {
        if self.pause_until_logout {
            return Message::PauseLogoutStatus;
        }
        Message::QuitExplained {
            minutes: self.paused_minutes.unwrap_or(0),
            background: self.background,
        }
    }
}

/// The order for a frontend whose UI could not be built: quit with code 1, which frees the
/// single-instance name so that a later launch is not left talking to nothing.
#[must_use]
pub const fn ui_failed() -> Order {
    Order::Quit { code: 1 }
}

/// What the rules go by.
#[derive(Clone, Debug)]
pub struct Window {
    launch: Launch,
    /// A status icon is shown now.
    icon: bool,
    /// How many seconds Paused has left, while it is shown.
    paused_left: Option<u64>,
    pause_until_logout: bool,
    /// Out of sight at the start, waiting for a status icon to appear.
    waiting: bool,
    /// Where the window is, as the frontend last said.
    seen: Seen,
}

/// Whether the window is on screen and has the focus, as the frontend last said.
#[derive(Clone, Copy, Debug, Default)]
struct Seen {
    shown: bool,
    active: bool,
}

impl Window {
    pub const fn new(launch: Launch) -> Self {
        Self {
            launch,
            icon: false,
            paused_left: None,
            pause_until_logout: false,
            waiting: false,
            seen: Seen {
                shown: false,
                active: false,
            },
        }
    }

    /// Whether the window is on screen, as the frontend says.
    pub const fn shown(&mut self, shown: bool) {
        self.seen.shown = shown;
    }

    /// Whether the window has the focus, as the frontend says.
    pub const fn active(&mut self, active: bool) {
        self.seen.active = active;
    }

    /// Whether the window is on screen.
    pub const fn on_screen(&self) -> bool {
        self.seen.shown
    }

    /// The status icon was clicked, or its Open chosen: hide the window when it is in front, else
    /// bring it there.
    pub const fn toggle(&self) -> Order {
        if self.seen.shown && self.seen.active {
            Order::Hide
        } else {
            Order::Show
        }
    }

    /// Whether a change of the protection state is told by a notification: this app runs the
    /// background part without a status icon to show it on.
    pub const fn tells_state(&self) -> bool {
        self.background() && self.launch.without_icon && !self.icon
    }

    /// The action of the desktop file this run was started for, if it was started for one.
    pub const fn action(&self) -> Option<crate::desktop::Action> {
        self.launch.action
    }

    /// Whether this app runs the background part, or waits in the background name's queue.
    pub const fn background(&self) -> bool {
        !self.launch.queued
    }

    /// The order the window starts with, given the setting "start minimized"; `None` keeps it out
    /// of sight. Only an app started with the session stays out of sight, and only one that runs
    /// the background part: launched from the menu, the window always shows. One that needs a
    /// status icon to be reached waits for it ([`Window::waited`]).
    pub const fn start(&mut self, start_minimized: bool) -> Option<Order> {
        if self.launch.autostarted && start_minimized && self.background() {
            self.waiting = !self.launch.without_icon;
            None
        } else {
            Some(Order::Show)
        }
    }

    /// Whether the start waits for a status icon.
    pub const fn waiting(&self) -> bool {
        self.waiting
    }

    /// The wait for a status icon is over: with none shown, the window shows after all.
    pub const fn waited(&mut self) -> Option<Order> {
        let waiting = self.waiting;
        self.waiting = false;
        if waiting && !self.icon {
            Some(Order::Show)
        } else {
            None
        }
    }

    /// Whether a status icon is shown, as it comes and goes with the panel.
    pub const fn icon(&mut self, shown: bool) {
        self.icon = shown;
    }

    /// The app that held the background name quit and this one runs the background part now.
    pub const fn acquired(&mut self) {
        self.launch.queued = false;
    }

    /// How long Paused has left, while it is shown.
    pub const fn paused_left(&mut self, left: Option<u64>) {
        self.paused_left = left;
    }

    pub const fn pause_until_logout(&mut self, enabled: bool) {
        self.pause_until_logout = enabled;
    }

    /// Whether closing the window keeps the app running: it runs the background part and the user
    /// can reach it again, through a status icon or the frontend's own way of running in the
    /// background. An app that only shows its window quits with it.
    pub const fn keeps_running(&self) -> bool {
        self.background() && (self.icon || self.launch.without_icon)
    }

    /// The user closed the window.
    pub const fn closed(&self) -> Order {
        if self.keeps_running() {
            Order::Hide
        } else {
            Order::Quit { code: 0 }
        }
    }

    /// The user chose Quit: it asks first. Quit does not end Paused, the Helper does at its
    /// deadline (ADR 0025), so the question only says how long Paused has left.
    pub fn quit(&self) -> Order {
        Order::ConfirmQuit(QuitReason {
            pause_until_logout: self.pause_until_logout,
            paused_minutes: self
                .paused_left
                .filter(|left| *left > 0)
                .map(|left| left.div_ceil(60)),
            background: self.background(),
        })
    }

    /// The user confirmed Quit: the app quits now, whatever Paused does.
    pub const fn quit_confirmed() -> Order {
        Order::Quit { code: 0 }
    }
}

#[cfg(test)]
mod tests;
