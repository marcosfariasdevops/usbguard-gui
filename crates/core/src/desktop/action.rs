//! The actions of the app's desktop file (ADR 0033): Protect, Lock and Pause, which a launcher
//! offers on the app's icon. The desktop file starts the app's program with [`FLAG`] and the
//! action's name; that launch hands the action to the app that runs
//! (`org.freedesktop.Application.ActivateAction`, see [`super::instance`]) or, when none does,
//! becomes the app and does it itself. The session changes the state as the window's menu does.

use crate::text::Message;

/// What starts an action's name among the program's arguments: `--action=lock`.
pub const FLAG: &str = "--action=";

/// How long the desktop file's Pause lasts, in minutes: a launcher's menu has no place to ask.
pub const PAUSE_MINUTES: u64 = 15;

/// An action of the desktop file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Back to Protected.
    Protect,
    /// Locked.
    Lock,
    /// Paused for [`PAUSE_MINUTES`].
    Pause,
}

impl Action {
    /// Every action, in the order the desktop file lists them.
    pub const ALL: [Self; 3] = [Self::Protect, Self::Lock, Self::Pause];

    /// The action's name in the desktop file (`[Desktop Action <name>]`) and on the bus.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Protect => "protect",
            Self::Lock => "lock",
            Self::Pause => "pause",
        }
    }

    /// The action called `name`, if there is one.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|action| action.name() == name)
    }

    /// The action an argument of the program asks for (`--action=<name>`), if it is one.
    #[must_use]
    pub fn from_argument(argument: &str) -> Option<Self> {
        Self::from_name(argument.strip_prefix(FLAG)?)
    }

    /// The words the desktop file shows for it.
    #[must_use]
    pub const fn message(self) -> Message {
        Message::DesktopAction(self)
    }
}
