//! A desktop with no bus for the tests: it records what the session showed through each part and
//! lets the test say what the desktop heard.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use super::{
    Autostart, Claim, Desktop, Heard, Instance, Look, MenuItem, Note, Notifications, Report,
    ScreenLock, StatusIcon,
};

/// What the session did through the fake desktop, in order.
#[derive(Clone, Debug, PartialEq)]
pub enum Shown {
    StatusIcon(Look, Vec<MenuItem>),
    Notification(String, Note),
    Withdrawn(String),
    Autostart(bool),
}

#[derive(Default)]
struct Recorded {
    shown: Vec<Shown>,
    /// The report each started part was given.
    reports: Vec<(Part, Report)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    StatusIcon,
    Notifications,
    ScreenLock,
    Instance,
}

/// The fake desktop; every clone is the same one.
#[derive(Clone, Default)]
pub struct FakeDesktop(Arc<Mutex<Recorded>>);

impl FakeDesktop {
    fn lock(&self) -> MutexGuard<'_, Recorded> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What the session showed so far.
    pub fn shown(&self) -> Vec<Shown> {
        self.lock().shown.clone()
    }

    /// The parts for a session: every one, or every one but the status icon.
    pub fn desktop(&self, status_icon: bool) -> Desktop {
        let part = |part| {
            Box::new(FakePart {
                desktop: self.clone(),
                part,
            })
        };
        Desktop {
            status_icon: status_icon.then(|| part(Part::StatusIcon) as Box<dyn StatusIcon>),
            notifications: Some(part(Part::Notifications)),
            screen_lock: Some(part(Part::ScreenLock)),
            autostart: Some(Arc::new(self.clone())),
            instance: Some(part(Part::Instance)),
        }
    }

    /// The desktop heard `heard`: the part it is about reports it, if that part was started.
    pub fn hear(&self, heard: Heard) {
        let part = match &heard {
            Heard::StatusIconShown(_) | Heard::StatusIconClicked | Heard::MenuChosen(_) => {
                Part::StatusIcon
            }
            Heard::NotificationAction { .. } => Part::Notifications,
            Heard::ScreenLocked(_) => Part::ScreenLock,
            Heard::Raise(_) => Part::Instance,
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
    fn claim(&mut self, _token: Option<&str>) -> Claim {
        Claim::First
    }

    fn start(&mut self, report: Report) {
        self.started(report);
    }
}
