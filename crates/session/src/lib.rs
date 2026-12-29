//! The session (ADR 0024): what any frontend needs between `usbguard-gui-core` and its widgets.
//!
//! A frontend starts one [`Session`] and then only talks to it: it sends commands (the methods of
//! [`Session`]) and is handed typed [`Event`]s on its UI thread. The session owns its threads and
//! its clocks: the connection thread that runs `usbguard_gui_core::connection`'s loop, the thread
//! that follows the Helper's state (ADR 0025), and the session thread, which holds the keeper, the
//! tickets of the requests in flight, the device and rule rows, the port outline with the user's
//! corrections and the activity log. None of them needs a call from the UI to keep going, and none
//! of them ends Paused: the Helper does. Its clocks are the rule listing (every three minutes while
//! connected, and when the window gains focus) and, while Paused or a change the keeper waits on
//! runs, a tick once a second that refreshes the time left and lets the keeper act on its times.
//!
//! A frontend's `main` calls [`start_up`] before it creates its application: the logger, the
//! arguments, the single instance and the background name, and whether to run at all. The session
//! then decides what the window does ([`Order`]): whether it shows at the start, whether closing it
//! keeps the app running, what Quit asks. In the app that runs the background part it also decides
//! what the user is told outside the window (ADR 0008, ADR 0011): it makes the status icon's look and
//! menu and every notification from its own values, in the words of the frontend's adapter, and acts
//! on what is chosen in them.
//!
//! The frontend gives the session a way to run a closure on its UI thread ([`Session::start`]'s
//! `ui`), its [`Identity`], and the parts of the desktop it has ([`desktop::Desktop`], the seam of
//! ADR 0024). Every event reaches the frontend's handler through the closure, in the order the
//! session made them; the session never names a toolkit or a bus interface of the desktop.

mod banner;
pub mod desktop;
#[cfg(any(test, feature = "fake"))]
pub mod fake;
mod helper;
mod identity;
mod logging;
mod ports_view;
mod question;
mod run;
mod section;
mod services;
mod settings;
mod start;
mod state_view;
#[cfg(test)]
mod tests;
mod window;

use std::path::PathBuf;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use futures_channel::mpsc::unbounded;
use usbguard_gui_core::activity::{Entry, activity_path};
use usbguard_gui_core::connection::{Connector, State};
use usbguard_gui_core::daemon::SystemBus;
/// The daemon's names a command and an event carry: a device, a rule, a listed rule line and why
/// a call failed. A frontend takes them from here, never from the daemon client (ADR 0024).
pub use usbguard_gui_core::daemon::{DeviceHandle, DeviceTarget, Error, RuleId, RuleLine};
use usbguard_gui_core::devices::{Action, Change, Outcome, Row, UsbIds};
use usbguard_gui_core::keeper::LetIn;
use usbguard_gui_core::ports::{PortId, Side};
use usbguard_gui_core::protect::HelperState;
use usbguard_gui_core::protection::{self, Protection, Wanted};
use usbguard_gui_core::rules_view::{self, Removal, RemoveOutcome};
use usbguard_gui_core::store::{self, File};

pub use banner::{Banner, Tone, connection_banner};
use desktop::{Desktop, Heard, Report};
pub use helper::{Changes, HelperLink, SystemHelper};
pub use identity::Identity;
pub use ports_view::{PortDetail, PortsView};
pub use question::Asking;
use run::{Inner, Input};
pub use section::Section;
pub use services::{
    ActiveView, Answer, EditChange, EditRequest, FirstRunEvent, Guide, Jobs, ModifiedNotice,
    PresetAction, PresetRules, PresetsEvent, PresetsStanding, PresetsView, Problem, Reach,
    SavedStore, ServiceParts, StoreState, SystemStore,
};
pub use settings::{Setting, SettingsView};
pub use start::{Arguments, Launch, StartUp, Started, start_up};
pub use state_view::{Choice, Headline, StateIcon};
use window::Window;
pub use window::{DeviceAsk, ICON_WAIT, Order, QuitReason, ui_failed};

/// A closure for the frontend's UI thread.
pub type Job = Box<dyn FnOnce() + Send>;

/// The time in seconds since the Unix epoch, as the session reads it.
pub trait Clock: Send + 'static {
    fn now(&self) -> u64;
}

/// The computer's clock.
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_secs())
    }
}

/// What the session runs on: the real system ([`Parts::system`]), or fakes in a test.
pub struct Parts<C, L> {
    /// The bus the connection loop reaches the daemon through.
    pub connector: C,
    /// The Helper's state and bookkeeping calls.
    pub helper: L,
    pub clock: Box<dyn Clock>,
    /// Reads the names of USB vendors and products; called once, on the connection thread.
    pub usb_ids: fn() -> UsbIds,
    /// Where sysfs is, for the ports (ADR 0013).
    pub sys: PathBuf,
    /// `ports.toml`, the user's corrections of the ports (ADR 0016); `None` keeps them in memory.
    pub ports_file: Option<PathBuf>,
    /// The activity log (#27); `None` keeps it in memory.
    pub activity_file: Option<PathBuf>,
    /// `settings.toml` (ADR 0009); `None` keeps the settings in memory.
    pub settings_file: Option<PathBuf>,
    /// The parts of the desktop there are.
    pub desktop: Desktop,
    /// How this run started ([`start_up`]).
    pub launch: Launch,
    /// How long an app started with the session to stay out of sight waits for a status icon.
    pub icon_wait: Duration,
    /// How long an action of the desktop file waits for the protection state to be known
    /// (ADR 0033).
    pub action_wait: Duration,
    /// How often the clock looks while something waits on it: the time left while Paused.
    pub tick: Duration,
    /// How often the rules are listed while connected: the daemon has no signal for them.
    pub listing_every: Duration,
    /// What the preset services and the first run run on (#233).
    pub services: ServiceParts<C>,
}

/// The tick of a real session: the time left changes once a second.
pub const TICK: Duration = Duration::from_secs(1);
/// How long an action of the desktop file waits for the protection state in a real session. One
/// that waited longer is not done: the user asked for it now, not for whenever the daemon answers.
pub const ACTION_WAIT: Duration = Duration::from_secs(30);
/// The rule listing of a real session.
pub const LISTING_EVERY: Duration = Duration::from_mins(3);

impl Parts<SystemBus, SystemHelper> {
    /// The system bus, the computer's clock, `/sys`, the files in the directories of the frontend
    /// `identity`, and the desktop's parts and the launch start-up found (`started`).
    #[must_use]
    pub fn system(identity: &Identity, started: Started) -> Self {
        let Started { desktop, launch } = started;
        let dirs = identity.dirs();
        Self {
            connector: SystemBus::new(),
            helper: SystemHelper::default(),
            clock: Box::new(SystemClock),
            usb_ids: UsbIds::load,
            sys: PathBuf::from("/sys"),
            ports_file: dirs.ports(),
            activity_file: activity_path(&dirs),
            settings_file: dirs.settings(),
            desktop,
            launch,
            icon_wait: ICON_WAIT,
            action_wait: ACTION_WAIT,
            tick: TICK,
            listing_every: LISTING_EVERY,
            services: ServiceParts::system(&dirs),
        }
    }
}

/// The protection state as the frontend shows it.
// why: each bool is a separate fact a frontend shows on its own, not states of one thing
#[expect(
    clippy::struct_excessive_bools,
    reason = "each bool is a separate fact a frontend shows on its own"
)]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProtectionView {
    /// `None` while not connected. An allowing state with no Paused hold of the Helper's is
    /// [`Protection::Custom`].
    pub shown: Option<Protection>,
    /// The helper that turns protection back on without a prompt is installed (ADR 0007).
    pub helper: bool,
    /// The baseline blocks unknown devices; when it does not, Protected cannot be reached.
    pub baseline_guarded: bool,
    /// The Helper can keep a deadline, so Paused is offered (ADR 0025).
    pub can_pause: bool,
    /// The Helper could not end Paused and tries again: an error, never Protected.
    pub end_failed: bool,
    /// When the Helper ends Paused, in seconds since the epoch.
    pub paused_until: Option<u64>,
    /// How many seconds Paused has left, while it is shown; refreshed by the session's tick.
    pub paused_left: Option<u64>,
    /// Paused ends when the session that requested it logs out.
    pub pause_until_logout: bool,
    /// When the devices Paused let in are blocked (#61).
    pub block_let_in_at: Option<u64>,
    /// When a switch for the screen lock that failed is asked again (#68).
    pub screen_retry_at: Option<u64>,
}

impl ProtectionView {
    /// How long Paused has left, short, for the state's name, while it is shown with a deadline.
    #[must_use]
    pub fn time_left(&self) -> Option<usbguard_gui_core::text::Message> {
        if self.pause_until_logout {
            return Some(usbguard_gui_core::text::Message::PauseLength {
                minutes: usbguard_gui_core::protection::PAUSE_UNTIL_LOGOUT,
            });
        }
        self.paused_left
            .map(|left| usbguard_gui_core::text::Message::PausedTime {
                minutes: left.div_ceil(60),
            })
    }

    /// How long Paused has left, in a sentence, while it is shown with a deadline.
    #[must_use]
    pub fn left(&self) -> Option<usbguard_gui_core::text::Message> {
        if self.pause_until_logout {
            return Some(usbguard_gui_core::text::Message::PauseLogoutStatus);
        }
        self.paused_left
            .map(|left| usbguard_gui_core::text::Message::PausedLeft {
                minutes: left.div_ceil(60),
            })
    }
}

/// What the user chose for a device outside its own row: from a notification, from the status
/// icon's menu, or from another page of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceChoice {
    /// Show the device.
    Show,
    Allow,
    Block,
    /// Allow always, which asks its question in the window first.
    AllowAlways,
}

/// The recent activity (#27).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActivityView {
    /// Oldest first.
    pub entries: Vec<Entry>,
    /// Why the file is not used, if it is not.
    pub problem: Option<store::Problem>,
    pub path: Option<PathBuf>,
}

/// The policy's rules, as the last listing found them.
#[derive(Clone, Debug, PartialEq)]
pub enum Rules {
    /// A listing arrived: the lines as the daemon listed them, the rows the list shows, and the
    /// changes from the rows before (`None`: too many to play one by one, replace them all).
    Listed {
        lines: Vec<RuleLine>,
        rows: Vec<rules_view::Row>,
        changes: Option<Vec<Change>>,
    },
    /// A listing failed: the rows before stay, and the rules are not known.
    Failed(Error),
    /// The daemon is out of reach: no rows, and the rules are not known.
    Cleared,
}

/// What the Rules page offers while requests wait for their password prompt: one prompt at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RulesOffer {
    /// A rule removal waits for its password prompt: the page says so.
    pub waiting: bool,
    /// Delete takes a click: neither a rule removal nor a device request waits for its password prompt.
    pub delete: bool,
}

impl RulesOffer {
    /// The offer while a rule removal (`rules`) or a device request (`devices`) waits for its password prompt.
    #[must_use]
    pub const fn of(rules: bool, devices: bool) -> Self {
        Self {
            waiting: rules,
            delete: !rules && !devices,
        }
    }
}

impl Default for RulesOffer {
    /// Nothing waits.
    fn default() -> Self {
        Self::of(false, false)
    }
}

/// What the session tells the frontend.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// Where the session stands with the daemon.
    Connection(State),
    /// Whether the daemon's policy has no rules; sent just before each connected state.
    PolicyEmpty(bool),
    /// The devices now, and the changes from the rows before, to play in order (each insert and
    /// update takes its row from `rows`).
    Devices {
        rows: Vec<Row>,
        changes: Vec<Change>,
    },
    /// A device request waits for its password prompt: one at a time.
    Busy(bool),
    /// A device request ended. `row` is the device as it was when it was asked for, so a sentence
    /// can name a device that has gone since; `None` when it was not in the rows or the request was
    /// refused while another one ran.
    DeviceFinished {
        handle: DeviceHandle,
        action: Action,
        outcome: Outcome,
        row: Option<Row>,
    },
    /// A device was plugged in and blocked; it is in the rows by now. `second_keyboard`: it is a
    /// keyboard and another keyboard is connected.
    DeviceBlocked {
        handle: DeviceHandle,
        second_keyboard: bool,
    },
    /// A device was plugged in while Paused and no rule matched it, so it was allowed.
    DeviceLetIn(DeviceHandle),
    /// The protection state, whenever any of it changes.
    Protection(ProtectionView),
    /// A change of state ended, whoever asked for it.
    Protected {
        wanted: Wanted,
        outcome: protection::Outcome,
    },
    /// Paused has ended. `late`: while no frontend saw it running. `let_in`: the devices connected
    /// and allowed that were not there when it began. `block_at`: when those the policy would not
    /// let in are blocked, in seconds since the epoch.
    PausedEnded {
        late: bool,
        let_in: Vec<DeviceHandle>,
        block_at: Option<u64>,
    },
    /// The grace period after Paused is over, and each device it let in was dealt with.
    LetInBlocked(Vec<(DeviceHandle, LetIn)>),
    /// The screen unlocked and the Locked it brought is over; `blocked` were plugged in meanwhile.
    Unlocked { blocked: Vec<DeviceHandle> },
    /// The rules, as listed.
    Rules(Rules),
    /// What the Rules page offers while requests wait, whenever it changes.
    RulesBusy(RulesOffer),
    /// A rule removal ended. `label` names the rule as the listing it was removed from showed it
    /// (`rules_view::Row::label`), so a sentence can name a rule that is gone since.
    RuleRemoved {
        removal: Removal,
        outcome: RemoveOutcome,
        label: String,
    },
    /// The ports, read again after the devices changed, a correction, or [`Session::refresh_ports`], and sent again
    /// when the rules listed or the active preset change what a port's dialog says.
    Ports(PortsView),
    /// The activity log, after each change.
    Activity(ActivityView),
    /// What the Helper's `ReadState` answered; `None` without a Helper that answers it.
    Helper(Option<HelperState>),
    /// An Allow always was sent, so its rule can go into the active preset.
    AllowAlwaysStarted,
    /// An Allow always ended, before the listing that follows it; `changed`: it may have written
    /// to the policy.
    AllowAlwaysEnded { changed: bool },
    /// The presets, the active preset and the rule editor (#233).
    Presets(PresetsEvent),
    /// The first-run assistant (#233).
    FirstRun(FirstRunEvent),
    /// The first-run page the state calls for, whenever it changes.
    Guide(Guide),
    /// The settings, after each change and once at the start.
    Settings(SettingsView),
    /// Whether a status icon is shown; never sent without a status icon part.
    StatusIcon(bool),
    /// Whether the screen is locked now; the keeper has it already.
    ScreenLocked(bool),
    /// A question before a change, finished (#365): the session holds the change until the frontend answers it
    /// ([`Session::answer`]) with this `serial`. It takes the place of an open question of the same `asking`. A
    /// frontend that cannot show it (no page of its own is there to ask) answers it cancelled.
    Asked {
        asking: Asking,
        serial: u64,
        question: usbguard_gui_core::text::Question,
    },
    /// The question of this kind no longer applies: the frontend closes it, and an answer to it does nothing.
    Withdrawn(Asking),
    /// What to do with the window or the app (ADR 0024): the answer to what the frontend reported,
    /// or the session's own rule at the start, after the wait for a status icon, on a raise asked
    /// for by another launch, and before a lock-out question that needs the window.
    Window(Order),
    /// This app took over the background part from one that quit: it shows the status icon and
    /// the notifications and follows the screen lock from now on.
    Background,
}

/// A correction of the ports (ADR 0016), saved to `ports.toml` at once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PortCorrection {
    /// Names the port; an empty name removes the name.
    Rename {
        id: PortId,
        name: String,
    },
    /// Puts the port on a side, or back on the firmware's (`None`).
    Place {
        id: PortId,
        side: Option<Side>,
    },
    Hide {
        id: PortId,
        hidden: bool,
    },
    /// Moves the port `step` places along its side, negative towards the start.
    Move {
        id: PortId,
        step: i32,
    },
    /// Back to what the firmware says, for one port or (`None`) every port.
    Reset(Option<PortId>),
    /// Adds a layout and makes it active, a copy of the active one when `copy`.
    AddLayout {
        name: String,
        copy: bool,
    },
    RenameLayout {
        index: usize,
        name: String,
    },
    RemoveLayout(usize),
    SwitchLayout(usize),
}

/// What the layout dialog of the Ports page does with the name it asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutForm {
    /// A layout that starts with the ports where the firmware puts them.
    New,
    /// A copy of the active layout.
    Duplicate,
    /// A new name for the layout at this index: there is always one to rename.
    Rename(usize),
}

impl LayoutForm {
    /// What the layout dialog `dialog` does with the name it asks for; `None` for a rename of no layout, which
    /// core does not offer.
    #[must_use]
    pub const fn of(dialog: &usbguard_gui_core::ports::dialog::LayoutDialog) -> Option<Self> {
        use usbguard_gui_core::ports::dialog::LayoutAsk;
        match (dialog.ask, dialog.renames) {
            (LayoutAsk::New, _) => Some(Self::New),
            (LayoutAsk::Duplicate, _) => Some(Self::Duplicate),
            (LayoutAsk::Rename, Some(index)) => Some(Self::Rename(index)),
            (LayoutAsk::Rename, None) => None,
        }
    }
}

impl PortCorrection {
    /// Whether the layout dialog can be accepted with `name` as typed: a layout needs a name, and blanks are none.
    #[must_use]
    pub fn layout_name_usable(name: &str) -> bool {
        !name.trim().is_empty()
    }

    /// What the layout dialog asks for once the user accepts it: the correction for `form` with
    /// `name` as typed (blanks around it do not count). `None` when the name is blank.
    #[must_use]
    pub fn from_layout_form(form: LayoutForm, name: &str) -> Option<Self> {
        if !Self::layout_name_usable(name) {
            return None;
        }
        let name = name.trim().to_owned();
        Some(match form {
            LayoutForm::Rename(index) => Self::RenameLayout { index, name },
            LayoutForm::New => Self::AddLayout { name, copy: false },
            LayoutForm::Duplicate => Self::AddLayout { name, copy: true },
        })
    }
}

/// The handle a frontend talks to the session through. Cheap to clone; every clone is the same
/// session.
#[derive(Clone)]
pub struct Session {
    inbox: Sender<Input>,
    services: Sender<services::Input>,
    settings: Arc<Mutex<SettingsView>>,
}

/// Starts the thread of the preset services and the first run, which answers `me`'s inbox and
/// reaches the session thread through `session`.
fn start_services<C>(
    parts: ServiceParts<C>,
    out: run::Out,
    (session, me, inbox): (
        Sender<Input>,
        Sender<services::Input>,
        std::sync::mpsc::Receiver<services::Input>,
    ),
    usb_ids: fn() -> UsbIds,
) where
    C: Connector + Send + 'static,
    C::Helper: usbguard_gui_core::apply::Helper,
{
    let setup = services::Setup {
        out,
        session,
        me,
        jobs: Arc::new(services::Reach::new(parts.bus)),
        store: parts.store,
        ids: UsbIds::default(),
        presets_dir: parts.presets_dir,
        state_file: parts.state_file,
        journal: parts.journal,
    };
    spawn("usbguard-services", move || {
        // read here, off the UI thread, for the names in the editor and the first run
        let setup = services::Setup {
            ids: usb_ids(),
            ..setup
        };
        services::run(setup, &inbox);
    });
}

impl Session {
    /// Starts the session on `parts`. `ui` runs a closure on the frontend's UI thread; each event
    /// reaches `handler` through it.
    pub fn start<C, L>(
        parts: Parts<C, L>,
        ui: impl Fn(Job) + Send + Sync + 'static,
        handler: impl Fn(Event) + Send + Sync + 'static,
    ) -> Self
    where
        C: Connector + Send + 'static,
        C::Helper: usbguard_gui_core::apply::Helper,
        L: HelperLink,
    {
        let (inbox, receiver) = channel();
        let (commands, loop_commands) = unbounded();
        let (asks, helper_asks) = unbounded();
        let Parts {
            connector,
            helper,
            clock,
            usb_ids,
            sys,
            ports_file,
            activity_file,
            settings_file,
            mut desktop,
            launch,
            icon_wait,
            action_wait,
            tick,
            listing_every,
            services: service_parts,
        } = parts;
        let (services, services_inbox) = channel();
        let settings_file = File::open(settings_file);
        let settings = Arc::new(Mutex::new(SettingsView::of(
            &settings_file,
            settings_file.problem().cloned(),
        )));
        let heard = inbox.clone();
        let report: Report = Arc::new(move |part: Heard| {
            // why: a failed send means the session thread has ended, and nobody is left to tell
            heard.send(Input::Desktop(part)).ok();
        });
        desktop.start(&report, !launch.queued);
        let (ids_out, ids_in) = channel();
        let updates = inbox.clone();
        spawn("usbguard-connection", move || {
            // read here, off the UI thread; a missing file only means fewer names
            let ids = usb_ids();
            // why: a failed send means the session thread has ended, and nobody is left to tell
            ids_out.send(ids).ok();
            futures_executor::block_on(usbguard_gui_core::connection::run_with(
                &connector,
                loop_commands,
                |update| {
                    // why: as above
                    updates.send(Input::Update(update)).ok();
                },
            ));
        });
        let states = inbox.clone();
        spawn("usbguard-helper-state", move || {
            helper::follow(&helper, helper_asks, |state| {
                // why: a failed send means the session thread has ended, and nobody is left to tell
                states.send(Input::Helper(state)).ok();
            });
        });
        let ui: Arc<dyn Fn(Job) + Send + Sync> = Arc::new(ui);
        let handler: Arc<dyn Fn(Event) + Send + Sync> = Arc::new(handler);
        start_services(
            service_parts,
            run::Out {
                ui: Arc::clone(&ui),
                handler: Arc::clone(&handler),
                tap: None,
            },
            (inbox.clone(), services.clone(), services_inbox),
            usb_ids,
        );
        let tap = services.clone();
        let settings_view = Arc::clone(&settings);
        spawn("usbguard-session", move || {
            // the names arrive before the first update, which is sent after them
            let ids = ids_in.recv().unwrap_or_default();
            let inner = Inner::new(
                run::Out {
                    ui,
                    handler,
                    tap: Some(tap),
                },
                run::Setup {
                    commands,
                    asks,
                    clock,
                    ids,
                    sys,
                    ports_file,
                    activity_file,
                    tick,
                    listing_every,
                    outside: run::Outside::new(
                        Window::new(launch),
                        icon_wait,
                        action_wait,
                        desktop,
                        report,
                        settings_file,
                        settings_view,
                    ),
                },
            );
            run::run(inner, &receiver);
        });
        Self {
            inbox,
            services,
            settings,
        }
    }

    fn send(&self, input: Input) {
        // why: a failed send means the session thread has ended, and there is nothing left to ask
        self.inbox.send(input).ok();
    }

    /// Ends the session's threads. A session the frontend keeps until it quits needs no call.
    pub fn stop(&self) {
        self.send(Input::Stop);
        // why: as above
        self.services.send(services::Input::Stop).ok();
    }

    /// Connects again now.
    pub fn retry(&self) {
        self.send(Input::Retry);
    }

    /// Allow, Block or Allow always for a device; answered by [`Event::DeviceFinished`], at once
    /// with [`Outcome::Busy`] while another device request waits. A Block that may leave no
    /// keyboard or mouse ends as [`Outcome::NeedsConfirmation`] and asks [`Asking::Block`]'s
    /// question.
    pub fn act(&self, handle: DeviceHandle, action: Action) {
        self.send(Input::Act { handle, action });
    }

    /// Move to Protected or Locked, or Paused for its default length. `unattended`: nobody can
    /// answer a password prompt. Answered by [`Event::Protected`]; a Locked that would leave no
    /// keyboard or mouse asks [`Asking::Lock`]'s question.
    pub fn protect(&self, wanted: Wanted, unattended: bool) {
        self.send(Input::Protect { wanted, unattended });
    }

    /// The user's answer to the question of `asking` asked with `serial` ([`Event::Asked`]):
    /// `confirm` makes the change it waits on, as asked; otherwise the change is dropped. Nothing
    /// happens when that question is no longer open: withdrawn ([`Event::Withdrawn`]), answered,
    /// or replaced by a newer one of its kind.
    pub fn answer(&self, asking: Asking, serial: u64, confirm: bool) {
        if asking.on_services() {
            self.service(move |s| s.answer(asking, serial, confirm));
        } else {
            self.send(Input::Answer(asking, serial, confirm));
        }
    }

    /// Paused for `minutes` (5, 15 or 60; anything else is 15) through the Helper's password
    /// prompt; the Helper ends it. Answered by [`Event::Protected`] for Paused.
    pub fn pause(&self, minutes: u64) {
        self.send(Input::Pause(minutes));
    }

    /// A frontend opened its Settings: the session looks again at what Locked while the screen is locked would
    /// stop, when that option is offered and on, without changing anything; answered by [`Event::Settings`]
    /// with [`SettingsView::lock_out`] when that changed.
    pub fn settings_opened(&self) {
        self.send(Input::SettingsOpened);
    }

    /// The settings as the session last sent them ([`Event::Settings`]), for a frontend that needs
    /// them before the first event arrives.
    #[must_use]
    pub fn settings(&self) -> SettingsView {
        self.settings
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Changes one setting and saves it; answered by [`Event::Settings`].
    pub fn set(&self, setting: Setting, on: bool) {
        self.send(Input::Setting(setting, on));
    }

    /// The user chose `choice` for the device `handle` outside its own row. The session acts, and
    /// asks the window only for what needs it ([`Order::ShowDevice`]): the device to look at, the
    /// question of Allow always, a lock-out warning.
    pub fn choose_device(&self, handle: DeviceHandle, choice: DeviceChoice) {
        self.send(Input::Choose(handle, choice));
    }

    /// The window came on screen (`true`) or went out of sight. While it is out of sight, a device
    /// action from a notification that fails is told by a notification of its own.
    pub fn window_shown(&self, shown: bool) {
        self.send(Input::WindowShown(shown));
    }

    /// The user's Refresh or Retry on the Rules page: lists the rules again now. A frontend whose
    /// page only comes up says so instead ([`Session::section_shown`]).
    pub fn refresh_rules(&self) {
        self.send(Input::RefreshRules);
    }

    /// The user closed the window; answered by [`Event::Window`]: hide it, or quit.
    pub fn window_closed(&self) {
        self.send(Input::WindowClosed);
    }

    /// The user chose Quit; answered by [`Event::Window`] with the question to ask.
    pub fn quit(&self) {
        self.send(Input::Quit);
    }

    /// The user confirmed Quit; answered by [`Event::Window`] with the order to quit.
    pub fn quit_confirmed(&self) {
        self.send(Input::QuitConfirmed);
    }

    /// The window gained (`true`) or lost focus: gaining it lists the rules while connected.
    pub fn window_active(&self, active: bool) {
        self.send(Input::WindowActive(active));
    }

    /// Deletes the rule `id` as the last listing showed it; answered by [`Event::RuleRemoved`], and
    /// by [`Asking::Delete`]'s question when that may leave no keyboard or mouse. Nothing happens
    /// while another removal waits, or for a rule the listing did not have.
    pub fn remove_rule(&self, id: RuleId) {
        self.send(Input::RemoveRule(id));
    }

    /// Reads the ports again, for a page that opens with no device event to go by.
    pub fn refresh_ports(&self) {
        self.send(Input::RefreshPorts);
    }

    /// Changes the corrections of the ports, saves them and reads the ports again.
    pub fn correct_ports(&self, correction: PortCorrection) {
        self.send(Input::CorrectPorts(correction));
    }

    /// Forgets the recent activity.
    pub fn clear_activity(&self) {
        self.send(Input::ClearActivity);
    }
}

fn spawn(name: &str, job: impl FnOnce() + Send + 'static) {
    if let Err(error) = thread::Builder::new().name(name.to_owned()).spawn(job) {
        log::error!("cannot start the {name} thread: {error}");
    }
}
