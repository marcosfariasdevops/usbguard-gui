//! Recent activity (#27): what was plugged in while the app ran and what the user did about it,
//! kept for one user in `activity.toml` in the state directory (ADR 0009).
//!
//! `USBGuard` has no history a user can read (its audit log needs root), so the app keeps its own:
//! one [`Entry`] for each device the daemon decided as it was plugged in, and one for each Allow,
//! Allow always and Block the user did in the app. The last [`LIMIT`] entries are kept.
//!
//! What is stored is a time, the device's name (or its ID when it has none), the port and what
//! happened. A serial number is never stored: [`Entry::of`] takes a [`Row`], which has none. The
//! texts are already plain (see [`crate::devices::text`]) and the page shows them as plain text.

#[cfg(test)]
mod tests;

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::daemon::DeviceTarget;
use crate::devices::text::{LIMIT as TEXT_LIMIT, sanitize};
use crate::devices::{Action, Outcome, Row};
use crate::store::{Document, File, Problem, state_path};
use crate::text::{self, Message};

/// How many entries are kept: the oldest go first.
pub const LIMIT: usize = 500;
/// The file's name in the app's state directory.
pub const ACTIVITY_FILE: &str = "activity.toml";

/// `activity.toml` in this user's state directory.
#[must_use]
pub fn activity_path() -> Option<PathBuf> {
    state_path().map(|path| path.with_file_name(ACTIVITY_FILE))
}

/// What happened.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Event {
    /// The device was plugged in and `USBGuard` allowed it.
    PluggedAllowed,
    /// The device was plugged in and `USBGuard` blocked it.
    PluggedBlocked,
    /// The device was plugged in and `USBGuard` rejected it.
    PluggedRejected,
    /// The user chose Allow.
    Allow,
    /// The user chose Allow always.
    AllowAlways,
    /// The user chose Block.
    Block,
}

impl Event {
    /// What `USBGuard` decided for a device that was plugged in.
    #[must_use]
    pub const fn plugged(target: DeviceTarget) -> Self {
        match target {
            DeviceTarget::Allow => Self::PluggedAllowed,
            DeviceTarget::Block => Self::PluggedBlocked,
            DeviceTarget::Reject => Self::PluggedRejected,
        }
    }

    /// What the user did.
    #[must_use]
    pub const fn done(action: Action) -> Self {
        match action {
            Action::Allow => Self::Allow,
            Action::AllowAlways { .. } => Self::AllowAlways,
            Action::Block => Self::Block,
        }
    }

    /// What to record when the request to do `action` ended as `outcome`: only a request that
    /// changed the device is an entry. Allow always counts when a rule that still blocks the
    /// device shadows its own, since the device was allowed now.
    #[must_use]
    pub const fn for_outcome(action: Action, outcome: &Outcome) -> Option<Self> {
        match outcome {
            Outcome::Done | Outcome::Shadowed => Some(Self::done(action)),
            _ => None,
        }
    }

    /// A stable name for the QML to switch on: no UI text.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::PluggedAllowed => "pluggedAllowed",
            Self::PluggedBlocked => "pluggedBlocked",
            Self::PluggedRejected => "pluggedRejected",
            Self::Allow => "allow",
            Self::AllowAlways => "allowAlways",
            Self::Block => "block",
        }
    }
}

/// One line of the activity.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct Entry {
    /// Seconds since the Unix epoch.
    pub time: u64,
    /// The device's name, or its ID when it has no name; empty when it has neither.
    pub device: String,
    /// The port: the name the user gave it, else the kernel's name for it; empty when unknown.
    pub port: String,
    pub event: Event,
}

impl Entry {
    /// The entry for `row`, which holds no serial number. `port` is the port as the ports module
    /// names it, or empty.
    #[must_use]
    pub fn of(row: &Row, port: &str, event: Event, time: u64) -> Self {
        Self {
            time,
            device: row.label().to_owned(),
            port: sanitize(port, TEXT_LIMIT),
            event,
        }
    }
}

/// The file's contents.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Activity {
    pub version: i64,
    /// Oldest first.
    pub entries: Vec<Entry>,
}

impl Default for Activity {
    fn default() -> Self {
        Self {
            version: Self::VERSION,
            entries: Vec::new(),
        }
    }
}

impl Document for Activity {
    const VERSION: i64 = 1;
}

/// Drops the oldest entries beyond [`LIMIT`].
fn trim(activity: &mut Activity) {
    let extra = activity.entries.len().saturating_sub(LIMIT);
    activity.entries.drain(..extra);
}

/// The activity on disk.
#[derive(Debug)]
pub struct Log {
    file: File<Activity>,
}

impl Log {
    /// Reads `path`. A file that cannot be used is reported by [`Log::problem`] and left as it is.
    #[must_use]
    pub fn open(path: Option<PathBuf>) -> Self {
        let mut file = File::<Activity>::open(path);
        if file.value().entries.len() > LIMIT {
            // a file edited by hand: keep the newest, as recording does; a file that cannot be
            // written is reported by `problem` and this run still has the trimmed entries
            let _ = file.update(trim);
        }
        Self { file }
    }

    /// Adds `entry` and drops the oldest beyond [`LIMIT`].
    ///
    /// # Errors
    /// Why it could not be written; it is kept until the app quits anyway.
    pub fn record(&mut self, entry: Entry) -> Result<(), Problem> {
        self.file.update(|activity| {
            activity.entries.push(entry);
            trim(activity);
        })
    }

    /// Forgets everything.
    ///
    /// # Errors
    /// As [`Log::record`].
    pub fn clear(&mut self) -> Result<(), Problem> {
        self.file.update(|activity| activity.entries.clear())
    }

    /// The entries, oldest first.
    #[must_use]
    pub fn entries(&self) -> &[Entry] {
        &self.file.value().entries
    }

    /// Why the file is not used, if it is not.
    #[must_use]
    pub const fn problem(&self) -> Option<&Problem> {
        self.file.problem()
    }

    #[must_use]
    pub fn path(&self) -> Option<&std::path::Path> {
        self.file.path()
    }

    /// The entries for the QML, newest first: `[{time, device, port, event}]`.
    #[must_use]
    pub fn to_json(&self) -> String {
        to_json(self.entries())
    }
}

/// `entries` (oldest first) for the QML, newest first: `[{time, device, port, event, eventText}]`.
#[must_use]
pub fn to_json(entries: &[Entry]) -> String {
    let entries: Vec<_> = entries
        .iter()
        .rev()
        .map(|e| {
            json!({
                "time": e.time,
                "device": e.device,
                "port": e.port,
                "event": e.event.key(),
                "eventText": text::show(&Message::ActivityEvent(e.event)).text,
            })
        })
        .collect();
    serde_json::Value::Array(entries).to_string()
}
