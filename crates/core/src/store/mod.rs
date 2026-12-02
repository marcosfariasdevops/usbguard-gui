//! What the app keeps for one user between runs (ADR 0009): its settings in the config directory
//! and its state in the state directory, each one TOML file with a `version`.
//!
//! A file this version cannot read, or one a newer version wrote, is reported and left as it is:
//! the app runs on the defaults and saves nothing to it until the user fixes or removes it. Writes
//! go to a temporary file that is flushed and renamed over the old one, so a crash leaves the old
//! file or the new one, never half of one.
//!
//! In the Flatpak the sandbox sets `XDG_CONFIG_HOME` and `XDG_STATE_HOME` to directories under
//! `~/.var/app/<id>`, writable and kept across updates (ADR 0005), so the same lookup works there.

#[cfg(test)]
mod tests;

use std::ffi::OsString;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::about;

/// The settings file's name in the app's config directory.
pub const SETTINGS_FILE: &str = "settings.toml";
/// The state file's name in the app's state directory.
pub const STATE_FILE: &str = "state.toml";

/// The app's directory under an XDG base directory: `xdg` when it is an absolute path, else
/// `home/fallback`; `None` when neither is usable.
#[must_use]
pub fn app_dir(xdg: Option<OsString>, home: Option<OsString>, fallback: &str) -> Option<PathBuf> {
    let base = xdg
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            home.map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .map(|h| h.join(fallback))
        })?;
    Some(base.join(about::NAME))
}

/// `settings.toml` in this user's config directory.
#[must_use]
pub fn settings_path() -> Option<PathBuf> {
    app_dir(
        std::env::var_os("XDG_CONFIG_HOME"),
        std::env::var_os("HOME"),
        ".config",
    )
    .map(|dir| dir.join(SETTINGS_FILE))
}

/// `state.toml` in this user's state directory.
#[must_use]
pub fn state_path() -> Option<PathBuf> {
    app_dir(
        std::env::var_os("XDG_STATE_HOME"),
        std::env::var_os("HOME"),
        ".local/state",
    )
    .map(|dir| dir.join(STATE_FILE))
}

/// A kind of file the store keeps.
pub trait Document: Serialize + DeserializeOwned + Default + Clone {
    /// The version this build writes and the newest it reads.
    const VERSION: i64;
}

/// The app's options, as the Settings page shows them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Settings {
    pub version: i64,
    /// Start with the session.
    pub autostart: bool,
    /// When started with the session, stay in the tray.
    pub start_minimized: bool,
    /// Switch to Locked while the screen is locked.
    pub lock_on_screen_lock: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            version: Self::VERSION,
            autostart: true,
            start_minimized: true,
            lock_on_screen_lock: false,
        }
    }
}

impl Document for Settings {
    const VERSION: i64 = 1;
}

/// What the app changed in the daemon and has to undo: the values to go back to, and when.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Hold {
    /// `InsertedDevicePolicy` and `ImplicitPolicyTarget` before the change, as the daemon names them.
    pub inserted: String,
    pub implicit: String,
    /// When Paused ends, in seconds since the Unix epoch; `None` when not Paused.
    pub paused_until: Option<u64>,
    /// Locked was switched on because the screen locked, and goes when it unlocks.
    pub screen_lock: bool,
}

/// The app's state between runs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct State {
    pub version: i64,
    pub hold: Option<Hold>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            version: Self::VERSION,
            hold: None,
        }
    }
}

impl Document for State {
    const VERSION: i64 = 1;
}

/// Why a file is not used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    /// It cannot be read, or is not a file this app wrote; the text says why.
    Unreadable(String),
    /// A newer version of the app wrote it.
    Newer(i64),
    /// It cannot be written; the text says why.
    Unwritable(String),
}

impl Problem {
    /// A stable name for the QML.
    #[must_use]
    pub const fn key(&self) -> &'static str {
        match self {
            Self::Unreadable(_) => "unreadable",
            Self::Newer(_) => "newer",
            Self::Unwritable(_) => "unwritable",
        }
    }

    /// The system's own words, for `unreadable` and `unwritable`.
    #[must_use]
    pub fn detail(&self) -> String {
        match self {
            Self::Unreadable(why) | Self::Unwritable(why) => why.clone(),
            Self::Newer(version) => version.to_string(),
        }
    }
}

/// Reads a document from its text.
///
/// # Errors
/// [`Problem::Unreadable`] for text that is not TOML, has no `version` or does not fit the
/// document; [`Problem::Newer`] for a newer version.
pub fn parse<T: Document>(text: &str) -> Result<T, Problem> {
    let table: toml::Table = text
        .parse()
        .map_err(|e: toml::de::Error| Problem::Unreadable(e.message().to_owned()))?;
    let version = table
        .get("version")
        .and_then(toml::Value::as_integer)
        .ok_or_else(|| Problem::Unreadable("no version".to_owned()))?;
    if version > T::VERSION {
        return Err(Problem::Newer(version));
    }
    toml::from_str(text).map_err(|e| Problem::Unreadable(e.message().to_owned()))
}

/// One document on disk, read once and written on every change.
#[derive(Clone, Debug)]
pub struct File<T> {
    path: Option<PathBuf>,
    value: T,
    problem: Option<Problem>,
    existed: bool,
}

impl<T: Document> File<T> {
    /// Reads `path`. A missing file gives the defaults; `None` (no home directory) too, and then
    /// nothing is ever saved.
    #[must_use]
    pub fn open(path: Option<PathBuf>) -> Self {
        let Some(path) = path else {
            return Self {
                path: None,
                value: T::default(),
                problem: Some(Problem::Unwritable("no home directory".to_owned())),
                existed: false,
            };
        };
        let (value, problem, existed) = match fs::read_to_string(&path) {
            Ok(text) => match parse(&text) {
                Ok(value) => (value, None, true),
                Err(problem) => (T::default(), Some(problem), true),
            },
            Err(e) if e.kind() == io::ErrorKind::NotFound => (T::default(), None, false),
            Err(e) => (T::default(), Some(Problem::Unreadable(e.to_string())), true),
        };
        Self {
            path: Some(path),
            value,
            problem,
            existed,
        }
    }

    #[must_use]
    pub const fn value(&self) -> &T {
        &self.value
    }

    /// Why the file is not used, if it is not.
    #[must_use]
    pub const fn problem(&self) -> Option<&Problem> {
        self.problem.as_ref()
    }

    /// Whether there was a file when it was opened: `false` on the first run.
    #[must_use]
    pub const fn existed(&self) -> bool {
        self.existed
    }

    #[must_use]
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// Keeps `value` and writes it, unless the file on disk is one this version does not use:
    /// then only this run sees the change.
    ///
    /// # Errors
    /// The problem that kept it from being written.
    pub fn save(&mut self, value: T) -> Result<(), Problem> {
        self.value = value;
        if let Some(problem @ (Problem::Unreadable(_) | Problem::Newer(_))) = &self.problem {
            return Err(problem.clone());
        }
        let Some(path) = &self.path else {
            return Err(Problem::Unwritable("no home directory".to_owned()));
        };
        let text = toml::to_string(&self.value).map_err(|e| Problem::Unwritable(e.to_string()))?;
        match write_atomically(path, &text) {
            Ok(()) => {
                self.problem = None;
                self.existed = true;
                Ok(())
            }
            Err(e) => {
                let problem = Problem::Unwritable(format!("{}: {e}", path.display()));
                self.problem = Some(problem.clone());
                Err(problem)
            }
        }
    }
}

pub(crate) fn write_atomically(path: &Path, text: &str) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let temp = path.with_extension("tmp");
    let mut file = fs::File::create(&temp)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    fs::rename(&temp, path)
}
