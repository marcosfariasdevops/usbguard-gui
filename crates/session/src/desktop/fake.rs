//! A desktop with no bus for the tests (of the session, and of a frontend with the `fake` feature): it records what the session showed through each part and
//! lets the test say what the desktop heard.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use super::{
    Action, Autostart, Background, BackgroundStatus, Claim, Desktop, Heard, Hold, Instance, Look,
    MenuItem, Note, Notifications, Report, ScreenLock, StatusIcon,
};

/// What the session did through the fake desktop, in order.
#[derive(Clone, Debug, PartialEq)]
pub enum Shown {
    StatusIcon(Look, Vec<MenuItem>),
    Notification(String, Note),
    Withdrawn(String),
    Autostart(bool),
}

struct Recorded {
    shown: Vec<Shown>,
    /// Each status the session showed for the app that runs in the background.
    statuses: Vec<String>,
    /// The report each started part was given.
    reports: Vec<(Part, Report)>,
    /// What claiming the single instance finds.
    claim: Claim,
    /// The action each claim was for.
    claimed_for: Vec<Option<Action>>,
    /// What asking for the background name finds.
    hold: Hold,
}

impl Default for Recorded {
    fn default() -> Self {
        Self {
            shown: Vec::new(),
            statuses: Vec::new(),
            reports: Vec::new(),
            claim: Claim::First,
            claimed_for: Vec::new(),
            hold: Hold::Held,
        }
    }
}

/// A part of the fake desktop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    StatusIcon,
    Notifications,
    ScreenLock,
    Instance,
    Background,
}

/// The fake desktop; every clone is the same one.
#[derive(Clone, Default)]
pub struct FakeDesktop(Arc<Mutex<Recorded>>);

impl FakeDesktop {
    fn lock(&self) -> MutexGuard<'_, Recorded> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What the session showed so far.
    #[must_use]
    pub fn shown(&self) -> Vec<Shown> {
        self.lock().shown.clone()
    }

    /// Each status the session showed for the app that runs in the background, in order.
    #[must_use]
    pub fn statuses(&self) -> Vec<String> {
        self.lock().statuses.clone()
    }

    /// Whether the session started `part`.
    #[must_use]
    pub fn started(&self, part: Part) -> bool {
        self.lock()
            .reports
            .iter()
            .any(|(started, _)| *started == part)
    }

    /// From now on, claiming the single instance finds `claim`.
    pub fn set_claim(&self, claim: Claim) {
        self.lock().claim = claim;
    }

    /// The action each claim of the single instance was for, in order.
    #[must_use]
    pub fn claimed_for(&self) -> Vec<Option<Action>> {
        self.lock().claimed_for.clone()
    }

    /// From now on, asking for the background name finds `hold`.
    pub fn set_hold(&self, hold: Hold) {
        self.lock().hold = hold;
    }

    /// The parts for a session: every one, or every one but the status icon.
    #[must_use]
    pub fn desktop(&self, status_icon: bool) -> Desktop {
        let part = |part| {
            Box::new(FakePart {
                desktop: self.clone(),
                part,
            })
        };
        Desktop {
            words: None,
            status_icon: status_icon.then(|| part(Part::StatusIcon) as Box<dyn StatusIcon>),
            notifications: Some(part(Part::Notifications)),
            screen_lock: Some(part(Part::ScreenLock)),
            autostart: Some(Arc::new(self.clone())),
            instance: Some(part(Part::Instance)),
            background: Some(part(Part::Background)),
            background_status: Some(part(Part::Background)),
        }
    }

    /// The desktop heard `heard`: the part it is about reports it, if that part was started.
    pub fn hear(&self, heard: Heard) {
        let part = match &heard {
            Heard::StatusIconShown(_) | Heard::StatusIconClicked | Heard::MenuChosen(_) => {
                Part::StatusIcon
            }
            Heard::NotificationAction { .. } => Part::Notifications,
            Heard::ScreenLocked(_) | Heard::ScreenLockAvailable(_) => Part::ScreenLock,
            Heard::Raise(_) | Heard::Action(_) => Part::Instance,
            Heard::BackgroundAcquired => Part::Background,
        };
        let report = self
            .lock()
            .reports
            .iter()
            .find(|(started, _)| *started == part)
            .map(|(_, report)| Arc::clone(report));
        if let Some(report) = report {
            report(heard);
        }
    }

    fn record(&self, shown: Shown) {
        self.lock().shown.push(shown);
    }
}

impl Autostart for FakeDesktop {
    fn set(&self, on: bool) -> Result<(), String> {
        self.record(Shown::Autostart(on));
        Ok(())
    }
}

struct FakePart {
    desktop: FakeDesktop,
    part: Part,
}

impl FakePart {
    fn started(&self, report: Report) {
        self.desktop.lock().reports.push((self.part, report));
    }
}

impl StatusIcon for FakePart {
    fn start(&mut self, report: Report) {
        self.started(report);
    }

    fn show(&mut self, look: Look, menu: Vec<MenuItem>) {
        self.desktop.record(Shown::StatusIcon(look, menu));
    }
}

impl Notifications for FakePart {
    fn start(&mut self, report: Report) {
        self.started(report);
    }

    fn show(&mut self, key: &str, note: Note) {
        self.desktop
            .record(Shown::Notification(key.to_owned(), note));
    }

    fn withdraw(&mut self, key: &str) {
        self.desktop.record(Shown::Withdrawn(key.to_owned()));
    }
}

impl ScreenLock for FakePart {
    fn start(&mut self, report: Report) {
        self.started(report);
    }
}

impl Instance for FakePart {
    fn claim(&mut self, _token: Option<&str>, action: Option<Action>) -> Claim {
        let mut desktop = self.desktop.lock();
        desktop.claimed_for.push(action);
        desktop.claim
    }

    fn start(&mut self, report: Report) {
        self.started(report);
    }
}

impl BackgroundStatus for FakePart {
    fn show(&mut self, status: &str) {
        self.desktop.lock().statuses.push(status.to_owned());
    }
}

impl Background for FakePart {
    fn request(&mut self) -> Hold {
        self.desktop.lock().hold
    }

    fn start(&mut self, report: Report) {
        self.started(report);
    }
}
