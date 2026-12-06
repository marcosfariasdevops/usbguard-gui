//! Start-up (ADR 0024): the one call a frontend's `main` makes before it creates its application.
//! It installs the logger, reads the arguments, claims the single instance under the frontend's own
//! app id and asks for the background name, and answers whether to run.

use usbguard_gui_core::desktop::autostart;

use crate::Identity;
use crate::desktop::{Action, Claim, Desktop, Hold};
use crate::logging;

/// The arguments the shared code reads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Arguments {
    /// `--verbose`: log at the debug level.
    pub verbose: bool,
    /// `--autostart`: the user's session started the app.
    pub autostart: bool,
    /// `--action=<name>`: the launcher started the app for an action of its desktop file
    /// (ADR 0033).
    pub action: Option<Action>,
}

impl Arguments {
    /// Reads `args`, the program's name left out; any other argument is not the shared code's.
    pub fn read<S: AsRef<str>>(args: impl IntoIterator<Item = S>) -> Self {
        let mut read = Self::default();
        for arg in args {
            match arg.as_ref() {
                "--verbose" => read.verbose = true,
                autostart::FLAG => read.autostart = true,
                // an action the app does not have is no action: the launch is a plain one
                other => read.action = Action::from_argument(other).or(read.action),
            }
        }
        read
    }
}

/// How this run started, as the session's rules for the window go by it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Launch {
    /// The user's session started the app (`--autostart`).
    pub autostarted: bool,
    /// Another app holds the background name: this one shows its window only and waits in the
    /// queue, until the name comes to it.
    pub queued: bool,
    /// The frontend runs in the background without a status icon, so closing its window keeps it
    /// running whether or not a status icon is shown.
    pub without_icon: bool,
    /// The action of the desktop file this run was started for, which no running app took: the
    /// session does it once it knows the protection state.
    pub action: Option<Action>,
}

/// What a frontend that runs starts its session with.
pub struct Started {
    /// The desktop's parts, the single instance claimed and the background name asked for.
    pub desktop: Desktop,
    pub launch: Launch,
}

/// What start-up answers.
pub enum StartUp {
    /// Run: create the application and start the session with [`Started`].
    Run(Started),
    /// Another app does what this run would: exit with code 0.
    AlreadyRunning,
    /// Do not start: exit with code 1.
    Failed,
}

impl StartUp {
    /// The code to exit with, when the frontend does not run.
    #[must_use]
    pub const fn exit_code(&self) -> Option<i32> {
        match self {
            Self::Run(_) => None,
            Self::AlreadyRunning => Some(0),
            Self::Failed => Some(1),
        }
    }
}

/// Starts up the frontend `identity` with the desktop's parts `desktop`; `without_icon`: it runs in
/// the background without a status icon. Reads the program's arguments and the activation token
/// its launcher gave it.
#[must_use]
pub fn start_up(identity: &Identity, desktop: Desktop, without_icon: bool) -> StartUp {
    let arguments = Arguments::read(std::env::args().skip(1));
    logging::init(arguments.verbose);
    let token = std::env::var("XDG_ACTIVATION_TOKEN").ok();
    begin(identity, desktop, arguments, token.as_deref(), without_icon)
}

/// [`start_up`] once the logger is in and the arguments are read.
pub(crate) fn begin(
    identity: &Identity,
    mut desktop: Desktop,
    arguments: Arguments,
    token: Option<&str>,
    without_icon: bool,
) -> StartUp {
    // one app per frontend: a second launch shows the first one's window, or hands it the action
    // it was started for, and ends here
    match desktop.claim(token, arguments.action) {
        Claim::Raised => {
            log::info!("already running; asked it to show its window or do the action");
            return StartUp::AlreadyRunning;
        }
        Claim::Unanswered => {
            log::error!(
                "{} is already running but did not answer; not starting a second one",
                identity.app_id
            );
            return StartUp::Failed;
        }
        Claim::First => {}
        Claim::Alone => log::info!("no session bus: running without the single-instance guard"),
    }
    // one background part per user session, whatever frontends are installed
    let queued = match desktop.request_background() {
        Hold::Held | Hold::Alone => false,
        Hold::Queued if arguments.autostart => {
            log::info!(
                "started with the session while another app runs in the background: nothing to do"
            );
            return StartUp::AlreadyRunning;
        }
        Hold::Queued => {
            log::info!("another app runs in the background: this one shows its window only");
            true
        }
    };
    StartUp::Run(Started {
        desktop,
        launch: Launch {
            autostarted: arguments.autostart,
            queued,
            without_icon,
            action: arguments.action,
        },
    })
}
