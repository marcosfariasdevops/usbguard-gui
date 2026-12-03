//! A frontend with no toolkit, for the tests (ADR 0024, docs/frontends.md): the smallest thing
//! that does what a frontend must, and so the proof that the session's contract is complete
//! without Qt or GTK, and the first thing a new frontend copies.
//!
//! What it provides is what every frontend provides: a way to run a closure on its UI thread (here
//! a channel that the thread which owns the [`Headless`] drains), a window that is shown or hidden
//! as the session orders ([`Window`]), and what happens to that window, reported back. The desktop
//! behind the seam is whatever the caller starts the session with: the scenario in `tests/` passes
//! the session's fake one. Everything else (the daemon, the Helper, the clocks, the files, the
//! words) is the session's.

use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use usbguard_gui_core::apply::Helper;
use usbguard_gui_core::connection::Connector;
use usbguard_gui_core::text::Message;
use usbguard_gui_session::{
    DeviceAsk, DeviceHandle, Event, HelperLink, Job, Order, Parts, QuitReason, Session,
};

/// The window, as the session's orders left it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Window {
    pub shown: bool,
    /// The activation token the last raise presented, if it had one.
    pub token: Option<String>,
    /// The Quit question on screen, with why it matters.
    pub asks_quit: Option<QuitReason>,
    /// The device the window put before the user last, and what for.
    pub device: Option<(DeviceHandle, DeviceAsk)>,
    /// What the window said in passing, oldest first.
    pub said: Vec<Message>,
    /// The code the app quit with, once it did.
    pub exit: Option<i32>,
}

/// The frontend: the session's handle, the UI thread's queue, the events so far and the window.
pub struct Headless {
    session: Session,
    jobs: Receiver<Job>,
    events: Receiver<Event>,
    seen: Vec<Event>,
    /// Where [`Headless::until`] starts looking in `seen`.
    since: usize,
    window: Window,
}

impl Headless {
    /// Starts the session on `parts`. The thread that owns the returned value is the UI thread:
    /// the session's closures and events run there, while it waits in [`Headless::until`] or
    /// [`Headless::run_for`].
    #[must_use]
    pub fn start<C, L>(parts: Parts<C, L>) -> Self
    where
        C: Connector + Send + 'static,
        C::Helper: Helper,
        L: HelperLink,
    {
        let (jobs_in, jobs) = channel::<Job>();
        let (events_in, events) = channel();
        let session = Session::start(
            parts,
            move |job| {
                // why: a failed send means the frontend is gone, and nobody is left to run the job
                jobs_in.send(job).ok();
            },
            move |event| {
                // why: as above
                events_in.send(event).ok();
            },
        );
        Self {
            session,
            jobs,
            events,
            seen: Vec::new(),
            since: 0,
            window: Window::default(),
        }
    }

    /// The session, to send it the user's commands.
    #[must_use]
    pub const fn session(&self) -> &Session {
        &self.session
    }

    #[must_use]
    pub const fn window(&self) -> &Window {
        &self.window
    }

    /// Every event so far, in the order the session sent them.
    #[must_use]
    pub fn seen(&self) -> &[Event] {
        &self.seen
    }

    /// From now on, [`Headless::until`] looks only at the events that come after this.
    pub fn mark(&mut self) {
        self.since = self.seen.len();
    }

    /// The first event since the last [`Headless::mark`] that `wanted` takes, running the UI
    /// thread until one arrives or `wait` has passed (`None`).
    pub fn until<T>(&mut self, wait: Duration, wanted: impl Fn(&Event) -> Option<T>) -> Option<T> {
        if let Some(found) = self.seen[self.since..].iter().find_map(&wanted) {
            return Some(found);
        }
        let end = Instant::now() + wait;
        while let Ok(job) = self
            .jobs
            .recv_timeout(end.saturating_duration_since(Instant::now()))
        {
            job();
            let from = self.seen.len();
            self.take_events();
            if let Some(found) = self.seen[from..].iter().find_map(&wanted) {
                return Some(found);
            }
        }
        None
    }

    /// Runs the UI thread for `time`, and returns the events it got.
    pub fn run_for(&mut self, time: Duration) -> Vec<Event> {
        let from = self.seen.len();
        let end = Instant::now() + time;
        while let Ok(job) = self
            .jobs
            .recv_timeout(end.saturating_duration_since(Instant::now()))
        {
            job();
            self.take_events();
        }
        self.seen[from..].to_vec()
    }

    /// The user closed the window: the session answers with what to do ([`Order::Hide`] or
    /// [`Order::Quit`]).
    pub fn close_window(&mut self) {
        self.session.window_closed();
    }

    /// The user confirmed the Quit question.
    pub fn confirm_quit(&mut self) {
        self.window.asks_quit = None;
        self.session.quit_confirmed();
    }

    /// Keeps the events that reached the UI thread, and does what the window orders say.
    fn take_events(&mut self) {
        while let Ok(event) = self.events.try_recv() {
            if let Event::Window(order) = &event {
                self.obey(order.clone());
            }
            self.seen.push(event);
        }
    }

    fn obey(&mut self, order: Order) {
        match order {
            Order::Show => self.show(true),
            Order::Hide => self.show(false),
            Order::Raise { token } => {
                self.window.token = token;
                self.show(true);
            }
            Order::ConfirmQuit(reason) => {
                self.window.asks_quit = Some(reason);
                self.show(true);
            }
            Order::Quit { code } => {
                self.show(false);
                self.window.exit = Some(code);
            }
            Order::ShowDevice { handle, ask } => {
                self.window.device = Some((handle, ask));
                if ask != DeviceAsk::Nothing {
                    self.show(true);
                }
            }
            Order::Say(message) => self.window.said.push(message),
        }
    }

    /// Shows or hides the window, and tells the session when that changed it.
    fn show(&mut self, shown: bool) {
        if self.window.shown != shown {
            self.window.shown = shown;
            self.session.window_shown(shown);
        }
    }
}

impl Drop for Headless {
    fn drop(&mut self) {
        self.session.stop();
    }
}
