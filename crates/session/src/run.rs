//! The session thread: everything the session decides, in the order it hears it. It takes what the
//! connection loop reports, what the Helper's `ReadState` answers and the frontend's commands from
//! one channel, keeps the keeper, the rows, the tickets, the ports and the activity log, and wakes
//! by itself for its clocks.

mod action;
mod desktop;
mod notes;
mod questions;
mod tray;

pub use desktop::Outside;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use futures_channel::mpsc::UnboundedSender;
use usbguard_gui_core::activity::{self, Entry, Log};
use usbguard_gui_core::connection::{Command, State, Update};
use usbguard_gui_core::daemon::{DeviceHandle, Error, RuleId, RuleLine};
use usbguard_gui_core::devices::{Action, Outcome, Request, Row, UsbIds, diff, rows};
use usbguard_gui_core::keeper::{Keeper, LetIn, Notice};
use usbguard_gui_core::ports::{self, Layouts, Outline};
use usbguard_gui_core::protect::HelperState;
use usbguard_gui_core::protection::{self, PAUSE_DEFAULT, Protection, Wanted};
use usbguard_gui_core::rules_view::{self, Removal};
use usbguard_gui_core::store::File;
use usbguard_gui_core::text::{Fault, Message};

use crate::desktop::Heard;
use crate::helper::Ask;
use crate::ports_view::{self, TemplatePreset};
use crate::question::Asking;
use crate::services;
use crate::settings::Setting;
use crate::window::{Order, Window};
use crate::{
    ActivityView, Clock, DeviceChoice, Event, Job, PortCorrection, PortsView, ProtectionView,
    Rules, RulesOffer,
};

/// What reaches the session thread.
pub enum Input {
    Update(Update),
    Helper(Option<HelperState>),
    Retry,
    Act {
        handle: DeviceHandle,
        action: Action,
        confirmed: bool,
    },
    Protect {
        wanted: Wanted,
        confirmed: bool,
        unattended: bool,
    },
    Pause(u64),
    SettingsOpened,
    Desktop(Heard),
    Choose(DeviceHandle, DeviceChoice),
    WindowShown(bool),
    Setting(Setting, bool),
    RefreshRules,
    WindowActive(bool),
    RemoveRule {
        id: RuleId,
        confirmed: bool,
    },
    RefreshPorts,
    CorrectPorts(PortCorrection),
    /// The active preset as the services thread has it now, for the template each port has in it.
    TemplatePreset(Option<TemplatePreset>),
    ClearActivity,
    ShowActivity,
    ReadHelper,
    SetActivePreset(String),
    WindowClosed,
    Quit,
    QuitConfirmed,
    /// The user's answer to the session thread's question of this kind.
    Answer(Asking, bool),
    Stop,
}

/// Where the events go: each to `handler`, through `ui`, and those a service follows to the
/// services thread (`tap`).
pub struct Out {
    pub ui: Arc<dyn Fn(Job) + Send + Sync>,
    pub handler: Arc<dyn Fn(Event) + Send + Sync>,
    pub tap: Option<Sender<services::Input>>,
}

impl Out {
    pub fn emit(&self, event: Event) {
        if let Some(tap) = &self.tap
            && services::hears(&event)
        {
            // why: a failed send means the services thread has ended, and nobody is left to tell
            tap.send(services::Input::Heard(Box::new(event.clone())))
                .ok();
        }
        let handler = Arc::clone(&self.handler);
        (self.ui)(Box::new(move || handler(event)));
    }
}

/// What the session thread starts from.
pub struct Setup {
    pub commands: UnboundedSender<Command>,
    pub asks: UnboundedSender<Ask>,
    pub clock: Box<dyn Clock>,
    pub ids: UsbIds,
    pub sys: PathBuf,
    pub ports_file: Option<PathBuf>,
    pub activity_file: Option<PathBuf>,
    pub tick: Duration,
    pub listing_every: Duration,
    pub outside: Outside,
}

/// What the loop says beside the state.
#[derive(Clone, Copy)]
struct Reported {
    /// The helper is installed.
    helper: bool,
    /// The baseline blocks unknown devices.
    guarded: bool,
}

/// The look at what Locked would stop, which the screen lock's option asks for.
#[derive(Clone, Copy)]
enum LockLook {
    /// None is on its way.
    None,
    /// One is on its way, with its ticket.
    Asked(u64),
    /// One is on its way and another was asked for since: its answer is for what was there before, so the
    /// session looks once more when it comes.
    AskedAgain(u64),
}

/// What the session thread keeps.
pub struct Inner {
    out: Out,
    commands: UnboundedSender<Command>,
    asks: UnboundedSender<Ask>,
    keeper: Keeper,
    clock: Box<dyn Clock>,
    ids: UsbIds,
    sys: PathBuf,
    connected: bool,
    rows: Vec<Row>,
    rule_rows: Vec<rules_view::Row>,
    ports_file: File<Layouts>,
    outline: Outline,
    ports_problem: Option<String>,
    /// The active preset, as the services thread last told of it.
    template_preset: Option<TemplatePreset>,
    /// The ports as the frontend was last given them.
    ports_shown: Option<PortsView>,
    activity: Log,
    next_ticket: u64,
    /// The device each device request in flight is about, as the rows had it when it was asked:
    /// the activity names it even when it has left the list by the time the request ends.
    asked: HashMap<u64, Row>,
    /// A device request waits: one at a time.
    busy: bool,
    /// A rule removal waits.
    rules_busy: bool,
    /// How the rule being removed is named, from the listing it was asked from.
    removing: String,
    /// The lock-out check in flight, if one is.
    lock_look: LockLook,
    /// The changes that wait for the answer to their question.
    held: questions::Held,
    /// What the loop last said beside the state.
    reported: Reported,
    /// The protection state last sent.
    shown: Option<ProtectionView>,
    tick: Duration,
    listing_every: Duration,
    next_tick: Option<Instant>,
    next_listing: Option<Instant>,
    /// The desktop's parts and the settings.
    outside: Outside,
}

/// Runs the session thread until the session is stopped.
pub fn run(mut inner: Inner, inbox: &Receiver<Input>) {
    inner.start_desktop();
    inner.show_activity();
    inner.refresh_ports();
    inner.show_protection();
    inner.show_tray();
    loop {
        let input = match inner.wait() {
            Some(wait) => match inbox.recv_timeout(wait) {
                Ok(input) => Some(input),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            },
            None => match inbox.recv() {
                Ok(input) => Some(input),
                Err(_) => return,
            },
        };
        match input {
            Some(Input::Stop) => return,
            Some(input) => inner.take(input),
            None => {}
        }
        inner.on_clock();
        inner.show_protection();
        inner.act_asked(Instant::now());
        inner.show_tray();
    }
}

impl Inner {
    pub fn new(out: Out, setup: Setup) -> Self {
        let activity = Log::open(setup.activity_file);
        if let Some(problem) = activity.problem() {
            log::warn!("activity file: {}: {}", problem.key(), problem.detail());
        }
        Self {
            out,
            keeper: Keeper::new(setup.commands.clone()),
            commands: setup.commands,
            asks: setup.asks,
            clock: setup.clock,
            ids: setup.ids,
            sys: setup.sys,
            connected: false,
            rows: Vec::new(),
            rule_rows: Vec::new(),
            ports_file: File::open(setup.ports_file),
            outline: Outline::default(),
            ports_problem: None,
            template_preset: None,
            ports_shown: None,
            activity,
            next_ticket: 0,
            asked: HashMap::new(),
            busy: false,
            rules_busy: false,
            removing: String::new(),
            lock_look: LockLook::None,
            held: questions::Held::default(),
            reported: Reported {
                helper: false,
                guarded: true,
            },
            shown: None,
            tick: setup.tick,
            listing_every: setup.listing_every,
            next_tick: None,
            next_listing: None,
            outside: setup.outside,
        }
    }

    fn emit(&self, event: Event) {
        self.out.emit(event);
    }

    fn send(&self, command: Command) -> bool {
        // why: a send fails only when the loop has ended, and then there is nothing to ask
        self.commands.unbounded_send(command).is_ok()
    }

    fn ask(&self, ask: Ask) {
        // why: a failed send means the helper thread has ended, and there is nobody left to ask
        self.asks.unbounded_send(ask).ok();
    }

    const fn ticket(&mut self) -> u64 {
        self.next_ticket += 1;
        self.next_ticket
    }

    /// How long until a clock is due; `None` while none runs.
    fn wait(&self) -> Option<Duration> {
        let now = Instant::now();
        [
            self.next_tick,
            self.next_listing,
            self.outside.icon_due(),
            self.outside.asked.due(),
        ]
        .into_iter()
        .flatten()
        .min()
        .map(|at| at.saturating_duration_since(now))
    }

    /// The clocks: the rule listing while connected, and the tick while the keeper waits on a time.
    fn on_clock(&mut self) {
        let now = Instant::now();
        self.icon_waited(now);
        if self.next_listing.is_some_and(|at| at <= now) {
            self.next_listing = Some(now + self.listing_every);
            self.send(Command::Refresh);
        }
        let waiting = self.connected
            && (self.keeper.deadline().is_some()
                || self.keeper.block_at().is_some()
                || self.keeper.retry_at().is_some());
        if !waiting {
            self.next_tick = None;
            return;
        }
        match self.next_tick {
            None => self.next_tick = Some(now + self.tick),
            Some(at) if at <= now => {
                self.next_tick = Some(now + self.tick);
                // checked against the clock, so it still holds after the computer slept; it never
                // ends Paused: the Helper does
                let notices = self.keeper.tick(self.clock.now());
                self.kept(notices);
            }
            Some(_) => {}
        }
    }

    fn take(&mut self, input: Input) {
        match input {
            Input::Update(update) => self.update(update),
            Input::Helper(state) => self.helper_read(state),
            Input::Retry => {
                self.send(Command::Retry);
            }
            Input::Act {
                handle,
                action,
                confirmed,
            } => self.act(handle, action, confirmed),
            Input::Protect {
                wanted,
                confirmed,
                unattended,
            } => self.protect(wanted, confirmed, unattended),
            Input::Pause(minutes) => self.pause(minutes),
            Input::SettingsOpened => self.look_at_lock_out(),
            Input::Desktop(heard) => self.heard(heard),
            Input::Choose(handle, choice) => self.choose(handle, choice),
            Input::WindowShown(shown) => self.outside.window.shown(shown),
            Input::Setting(setting, on) => self.change_setting(setting, on),
            Input::RefreshRules => {
                self.send(Command::Refresh);
            }
            Input::WindowActive(active) => {
                self.outside.window.active(active);
                if active && self.connected {
                    self.send(Command::Refresh);
                }
            }
            Input::RemoveRule { id, confirmed } => self.remove_rule(id, confirmed),
            Input::RefreshPorts => self.refresh_ports(),
            Input::CorrectPorts(correction) => self.correct_ports(&correction),
            Input::TemplatePreset(preset) => {
                self.template_preset = preset;
                self.show_ports(false);
            }
            Input::ClearActivity => {
                if let Err(problem) = self.activity.clear() {
                    log::warn!(
                        "activity not cleared: {}: {}",
                        problem.key(),
                        problem.detail()
                    );
                }
                self.show_activity();
            }
            Input::ShowActivity => self.show_activity(),
            Input::ReadHelper => self.ask(Ask::Read),
            Input::SetActivePreset(id) => self.ask(Ask::SetActivePreset(id)),
            Input::WindowClosed => {
                let order = self.outside.window.closed();
                self.order(order);
            }
            Input::Quit => {
                let order = self.outside.window.quit();
                self.order(order);
            }
            Input::Answer(asking, confirm) => self.answer(asking, confirm),
            Input::QuitConfirmed => {
                log::info!("quitting; the USBGuard service keeps protecting");
                self.order(Window::quit_confirmed());
            }
            Input::Stop => {}
        }
    }

    fn update(&mut self, update: Update) {
        if matches!(
            update,
            Update::State(_)
                | Update::Protection { .. }
                | Update::Protected { .. }
                // the end of any change is when the keeper asks again for one of its own that met it
                | Update::Finished { .. }
                | Update::Removed { .. }
                | Update::LetIn { .. }
                | Update::LetInBlocked(_)
                | Update::FoundLetIn(_)
                | Update::Blocked { .. }
        ) {
            let notices = self.keeper.hear(&update, self.clock.now());
            self.kept(notices);
        }
        match update {
            Update::State(state) => self.state(state),
            Update::Policy { empty } => self.emit(Event::PolicyEmpty(empty)),
            Update::Devices(devices) => {
                let new = rows(&devices, &self.ids);
                self.replace(new);
            }
            Update::Rules(result) => self.listed(result),
            Update::Removed { removal, outcome } => {
                log::info!("rule removal: {}", outcome.key());
                if let rules_view::RemoveOutcome::Failed(error) = &outcome {
                    log::warn!("rule removal failed: {}", error.for_log());
                }
                self.rules_busy = false;
                self.emit_rules_offer();
                let label = std::mem::take(&mut self.removing);
                let asked = match &outcome {
                    rules_view::RemoveOutcome::NeedsConfirmation { lockout, names } => {
                        Some((removal.id, label.clone(), lockout.certainty, names.clone()))
                    }
                    _ => None,
                };
                self.emit(Event::RuleRemoved {
                    removal,
                    outcome,
                    label,
                });
                if let Some((id, label, certainty, names)) = asked {
                    self.ask_delete(id, &label, certainty, &names);
                }
            }
            Update::Finished { request, outcome } => self.finish(&request, outcome),
            Update::Protection {
                now: _,
                baseline,
                helper,
            } => {
                let came_or_went = self.reported.helper != helper;
                self.reported = Reported {
                    helper,
                    guarded: Protection::baseline_guarded(baseline),
                };
                if came_or_went {
                    // the screen lock's option is offered only with the Helper
                    self.look_at_lock_out();
                }
            }
            Update::Protected { request, outcome } => self.protected(&request, outcome),
            // the keeper heard them above
            Update::LetIn { .. } | Update::LetInBlocked(_) | Update::FoundLetIn(_) => {}
            Update::Plugged { device } => {
                // after the rows and the ports, so the port has its name
                let row = Row::new(&device, &self.ids);
                self.note(&row, activity::Event::plugged(row.state));
            }
            Update::Blocked {
                device,
                second_keyboard,
            } => {
                log::info!("device {} was plugged in and blocked", device.handle);
                self.emit(Event::DeviceBlocked {
                    handle: device.handle,
                    second_keyboard,
                });
                self.note_blocked(device.handle, second_keyboard);
            }
        }
    }

    fn state(&mut self, state: State) {
        // Counts and kinds only: a device serial is never logged.
        match &state {
            State::Connected { devices } => {
                log::info!("connected to USBGuard, {} devices", devices.len());
            }
            State::Error(why) | State::Incompatible(why) => log::warn!("{}: {why}", state.key()),
            _ => log::info!("{}", state.key()),
        }
        let new = if let State::Connected { devices } = &state {
            rows(devices, &self.ids)
        } else {
            Vec::new()
        };
        self.connected = matches!(state, State::Connected { .. });
        self.outside.asked.connection(&state);
        if !self.connected {
            self.rule_rows.clear();
            self.emit(Event::Rules(Rules::Cleared));
            self.withdraw_gone();
        }
        self.next_listing = self.connected.then(|| Instant::now() + self.listing_every);
        // the daemon restarting or another tool setting the parameters back ends a failure without
        // an answer to it: the state is not what failed any more
        self.outside.tray.recovered();
        if !self.connected {
            // after a restart the handles start again: none of the notifications is true
            self.withdraw_notes();
        }
        self.emit(Event::Connection(state));
        self.replace(new);
    }

    /// The rows are now `new`: sends them with the changes from the rows before, and the ports,
    /// since a device that came or went may be a hub or a dock with ports of its own (ADR 0013).
    fn replace(&mut self, new: Vec<Row>) {
        let changes = diff(&self.rows, &new);
        self.rows = new;
        self.emit(Event::Devices {
            rows: self.rows.clone(),
            changes,
        });
        self.withdraw_gone();
        self.reconcile_notes();
        self.refresh_ports();
    }

    fn listed(&mut self, result: Result<Vec<RuleLine>, Error>) {
        match result {
            Ok(lines) => {
                // Counts only: a rule can hold a device serial, which is never logged.
                log::info!("{} rules listed", lines.len());
                let new = rules_view::rows(&lines, &self.ids);
                let changes = rules_view::diff(&self.rule_rows, &new);
                // `None` is a listing with too many changes to play one by one
                let differs = changes.as_ref().is_none_or(|played| !played.is_empty());
                self.rule_rows.clone_from(&new);
                self.emit(Event::Rules(Rules::Listed {
                    lines,
                    rows: new,
                    changes,
                }));
                self.withdraw_gone();
                if differs {
                    // the rules that name a port may be others now
                    self.show_ports(false);
                }
            }
            Err(error) => {
                log::warn!("listing the rules failed: {}", error.for_log());
                self.emit(Event::Rules(Rules::Failed(error)));
            }
        }
    }

    fn set_busy(&mut self, busy: bool) {
        if self.busy != busy {
            self.busy = busy;
            self.emit(Event::Busy(busy));
            // Delete of a rule is off meanwhile: one prompt at a time
            self.emit_rules_offer();
        }
    }

    /// Says what the Rules page offers now that a request began or ended.
    fn emit_rules_offer(&mut self) {
        self.emit(Event::RulesBusy(RulesOffer::of(self.rules_busy, self.busy)));
    }

    fn act(&mut self, handle: DeviceHandle, action: Action, confirmed: bool) {
        if self.busy {
            // one change at a time: say so, so that whoever asked is not left waiting
            self.emit(Event::DeviceFinished {
                handle,
                action,
                outcome: Outcome::Busy,
                row: None,
            });
            return;
        }
        let ticket = self.ticket();
        if matches!(action, Action::AllowAlways { .. }) {
            self.emit(Event::AllowAlwaysStarted);
        }
        let row = self.rows.iter().find(|row| row.handle == handle).cloned();
        let request = Request {
            ticket,
            device: handle,
            action,
            confirmed,
        };
        if self.send(Command::Act(request)) {
            if let Some(row) = row {
                self.asked.insert(ticket, row);
            }
            self.set_busy(true);
        }
    }

    fn finish(&mut self, request: &Request, outcome: Outcome) {
        log::info!("device action {:?}: {}", request.action, outcome.key());
        if let Outcome::Failed { error, .. } = &outcome {
            log::warn!(
                "device action {:?} failed: {}",
                request.action,
                error.for_log()
            );
        }
        if matches!(request.action, Action::AllowAlways { .. }) {
            // before the listing that follows the request
            self.emit(Event::AllowAlwaysEnded {
                changed: !matches!(
                    outcome,
                    Outcome::Busy | Outcome::Gone | Outcome::NeedsConfirmation { .. }
                ),
            });
        }
        if matches!(outcome, Outcome::NeedsConfirmation { .. }) {
            // a Block from a notification runs with the window hidden: the question needs it
            self.order(Order::Show);
        }
        let row = self.asked.remove(&request.ticket);
        if let Some(row) = &row
            && let Some(event) = activity::Event::for_outcome(request.action, &outcome)
        {
            self.note(row, event);
        }
        self.set_busy(false);
        self.note_finished(request.device, &outcome, row.as_ref());
        let asked = match &outcome {
            Outcome::NeedsConfirmation { lockout, names } => {
                let label = row
                    .as_ref()
                    .or_else(|| self.rows.iter().find(|row| row.handle == request.device))
                    .map_or_else(String::new, |row| row.label().to_owned());
                Some((label, lockout.certainty, names.clone()))
            }
            _ => None,
        };
        self.emit(Event::DeviceFinished {
            handle: request.device,
            action: request.action,
            outcome,
            row,
        });
        if let Some((label, certainty, names)) = asked {
            self.ask_block((request.device, request.action, label), certainty, &names);
        }
    }

    fn protect(&mut self, wanted: Wanted, confirmed: bool, unattended: bool) {
        if wanted == Wanted::Paused {
            self.pause(PAUSE_DEFAULT);
            return;
        }
        let ticket = self.ticket();
        self.send(Command::Protect(protection::Request {
            ticket,
            wanted,
            confirmed,
            unattended,
            check_only: false,
        }));
    }

    fn pause(&mut self, minutes: u64) {
        let ticket = self.ticket();
        if let Some(command) = self.keeper.pause(ticket, minutes) {
            self.send(command);
        } else {
            log::warn!("Paused is not offered: the helper cannot keep a deadline");
            self.emit(Event::Protected {
                wanted: Wanted::Paused,
                outcome: protection::Outcome::NoHelper,
            });
        }
    }

    /// Whether the Helper is installed, as the protection state last said.
    const fn helper_installed(&self) -> bool {
        self.reported.helper
    }

    /// Looks at what Locked would stop, once at a time: a look asked for while one is on its way waits for its
    /// answer (the daemon takes one request at a time and would answer the second that it is busy).
    fn check_lock_out(&mut self) {
        if let LockLook::Asked(ticket) | LockLook::AskedAgain(ticket) = self.lock_look {
            self.lock_look = LockLook::AskedAgain(ticket);
            return;
        }
        let ticket = self.ticket();
        self.lock_look = LockLook::Asked(ticket);
        self.send(Command::Protect(protection::Request {
            ticket,
            wanted: Wanted::Locked,
            confirmed: false,
            unattended: true,
            check_only: true,
        }));
    }

    fn protected(&mut self, request: &protection::Request, outcome: protection::Outcome) {
        if request.check_only {
            let again = match self.lock_look {
                LockLook::Asked(ticket) if ticket == request.ticket => false,
                LockLook::AskedAgain(ticket) if ticket == request.ticket => true,
                LockLook::None | LockLook::Asked(_) | LockLook::AskedAgain(_) => return,
            };
            self.lock_look = LockLook::None;
            let names = match outcome {
                protection::Outcome::NeedsConfirmation { names, .. } => names,
                _ => Vec::new(),
            };
            self.lock_out_checked(names, again);
            return;
        }
        log::info!("protection {:?}: {}", request.wanted, outcome.key());
        if let protection::Outcome::Failed(error) = &outcome {
            log::warn!(
                "protection {:?} failed: {}",
                request.wanted,
                error.for_log()
            );
        }
        let asked = match &outcome {
            protection::Outcome::NeedsConfirmation { names, .. } => {
                // asked for from the status icon with the window hidden: the question needs it
                self.order(Order::Show);
                Some(names.clone())
            }
            _ => None,
        };
        self.protect_ended(request.wanted, &outcome);
        self.emit(Event::Protected {
            wanted: request.wanted,
            outcome,
        });
        if let Some(names) = asked {
            self.ask_lock(&names);
        }
    }

    /// Takes in what the Helper's `ReadState` answered.
    fn helper_read(&mut self, state: Option<HelperState>) {
        self.emit(Event::Helper(state.clone()));
        self.outside.asked.helper_read();
        self.helper_keeps_state(state.is_some());
        let notices = self.keeper.helper_state(state, self.clock.now());
        self.kept(notices);
    }

    /// Acts on what the keeper says.
    fn kept(&mut self, notices: Vec<Notice>) {
        for notice in notices {
            match notice {
                Notice::Deadline(_) => {}
                Notice::LetIn(handle) => {
                    log::info!("device {handle} was let in while Paused");
                    self.emit(Event::DeviceLetIn(handle));
                    self.note_let_in(handle);
                }
                Notice::PausedEnded {
                    late,
                    let_in,
                    block_at,
                } => {
                    log::info!(
                        "Paused ended{}",
                        if late {
                            " while the app was not running"
                        } else {
                            ""
                        }
                    );
                    self.note_paused_ended(late, &let_in, block_at);
                    self.emit(Event::PausedEnded {
                        late,
                        let_in,
                        block_at,
                    });
                }
                Notice::LetInBlocked(results) => {
                    for (handle, result) in &results {
                        log::info!(
                            "device {handle} let in while Paused: {}",
                            let_in_key(result)
                        );
                    }
                    self.note_let_in_blocked(&results);
                    self.emit(Event::LetInBlocked(results));
                }
                Notice::EndFailed(outcome) => {
                    log::warn!("Paused could not be ended: {}", outcome.key());
                }
                Notice::ReadState => self.ask(Ask::Read),
                Notice::Settle => self.ask(Ask::Settle),
                Notice::Unlocked { blocked } => {
                    log::info!("the screen unlocked; Locked is over");
                    self.note_unlocked(&blocked);
                    self.emit(Event::Unlocked { blocked });
                }
                Notice::ScreenFailed { locking, outcome } => {
                    log::warn!(
                        "Locked could not be {} as the screen {}: {}",
                        if locking { "switched on" } else { "left" },
                        if locking { "locked" } else { "unlocked" },
                        outcome.key()
                    );
                }
            }
        }
    }

    /// Sends the protection state when any of it changed, the time left included.
    fn show_protection(&mut self) {
        let shown = self.keeper.shown();
        let paused_until = self.keeper.deadline();
        let now = self.clock.now();
        let view = ProtectionView {
            shown,
            helper: self.reported.helper,
            baseline_guarded: self.reported.guarded,
            can_pause: self.keeper.can_pause(),
            end_failed: self.keeper.end_failed(),
            paused_until,
            paused_left: paused_until
                .filter(|_| shown == Some(Protection::Paused))
                .map(|until| until.saturating_sub(now)),
            block_let_in_at: self.keeper.block_at(),
            screen_retry_at: self.keeper.retry_at(),
        };
        if self.shown.as_ref() == Some(&view) {
            return;
        }
        if self.shown.as_ref().map(|old| old.shown) != Some(shown)
            && let Some(shown) = shown
        {
            log::info!("protection: {shown:?}");
            if matches!(shown, Protection::Protected | Protection::Locked) {
                self.outside.tray.recovered();
            }
        }
        self.outside.window.paused_left(view.paused_left);
        self.shown = Some(view.clone());
        self.emit(Event::Protection(view));
    }

    fn remove_rule(&mut self, id: RuleId, confirmed: bool) {
        if self.rules_busy {
            return;
        }
        let Some((text, label)) = self
            .rule_rows
            .iter()
            .find(|row| row.id == id)
            .map(|row| (row.raw.clone(), row.label().to_owned()))
        else {
            return;
        };
        let ticket = self.ticket();
        let removal = Removal {
            ticket,
            id,
            text,
            confirmed,
        };
        if self.send(Command::Remove(removal)) {
            self.removing = label;
            self.rules_busy = true;
            self.emit_rules_offer();
        }
    }

    /// Reads the ports in sysfs, with the rows in them and the active layout's corrections; no
    /// ports when sysfs cannot be read.
    fn refresh_ports(&mut self) {
        let map = ports::scan(&self.sys).unwrap_or_else(|error| {
            log::warn!("cannot read the USB ports from sysfs: {error}");
            ports::Map::default()
        });
        self.outline = Outline::new(&map, &self.rows, self.ports_file.value().current());
        self.show_ports(true);
    }

    /// Sends the ports as they were last read, with what each port's dialog says of the active preset and of the
    /// rules listed (#344). Unless `always`, only when that differs from what the frontend has.
    fn show_ports(&mut self, always: bool) {
        let preset = self.template_preset.as_ref();
        let view = PortsView {
            outline: self.outline.clone(),
            layouts: self.ports_file.value().clone(),
            problem: self.ports_problem.clone(),
            preset: preset.map(|preset| preset.name.clone()),
            details: ports_view::details(&self.outline, preset, &self.rule_rows),
            devices: self.rows.clone(),
        };
        if !always && self.ports_shown.as_ref() == Some(&view) {
            return;
        }
        self.ports_shown = Some(view.clone());
        self.emit(Event::Ports(view));
    }

    /// Changes the corrections, saves them and reads the ports again.
    fn correct_ports(&mut self, correction: &PortCorrection) {
        let outline = self.outline.clone();
        let saved = self
            .ports_file
            .update(|layouts| correct(correction, layouts, &outline));
        self.ports_problem = saved.err().map(|problem| {
            log::warn!("port corrections not saved: {}", problem.detail());
            Message::explain_fault(Fault::from(&problem))
        });
        self.refresh_ports();
    }

    /// Adds an entry for `row` to the activity (#27), with the port as the user named it.
    fn note(&mut self, row: &Row, event: activity::Event) {
        let port = self
            .outline
            .port_name(&row.port)
            .unwrap_or_else(|| row.port.clone());
        let entry = Entry::of(row, &port, event, self.clock.now());
        if let Err(problem) = self.activity.record(entry) {
            // the entry stays until the session ends
            log::warn!(
                "activity not saved: {}: {}",
                problem.key(),
                problem.detail()
            );
        }
        self.show_activity();
    }

    fn show_activity(&self) {
        self.emit(Event::Activity(ActivityView {
            entries: self.activity.entries().to_vec(),
            problem: self.activity.problem().cloned(),
            path: self.activity.path().map(Path::to_path_buf),
        }));
    }
}

fn correct(correction: &PortCorrection, layouts: &mut Layouts, outline: &Outline) {
    match correction {
        PortCorrection::Rename { id, name } => {
            layouts
                .current_mut()
                .correct(id, |c| c.name.clone_from(name));
        }
        PortCorrection::Place { id, side } => {
            // a port moved to another side starts at that side's end
            layouts.current_mut().correct(id, |c| {
                c.side = *side;
                c.order = None;
            });
        }
        PortCorrection::Hide { id, hidden } => {
            layouts.current_mut().correct(id, |c| c.hidden = *hidden);
        }
        PortCorrection::Move { id, step } => {
            layouts.move_along(outline, id, *step);
        }
        PortCorrection::Reset(None) => layouts.reset_all(),
        PortCorrection::Reset(Some(id)) => layouts.reset(id),
        PortCorrection::AddLayout { name, copy } => {
            layouts.add(name, *copy);
        }
        PortCorrection::RenameLayout { index, name } => {
            layouts.rename(*index, name);
        }
        PortCorrection::RemoveLayout(index) => {
            layouts.remove(*index);
        }
        PortCorrection::SwitchLayout(index) => {
            layouts.switch(*index);
        }
    }
}

const fn let_in_key(result: &LetIn) -> &'static str {
    match result {
        LetIn::Blocked => "blocked",
        LetIn::Settled => "settled",
        LetIn::LastInput => "lastInput",
        LetIn::Failed(_) => "failed",
    }
}
