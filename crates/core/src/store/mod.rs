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

// why: the root helper runs this module; a panic there is a denial of service
#![cfg_attr(not(test), deny(clippy::indexing_slicing))]

#[cfg(test)]
mod tests;

use std::ffi::OsString;
use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// The settings file's name in the app's config directory.
pub const SETTINGS_FILE: &str = "settings.toml";
/// The state file's name in the app's state directory.
pub const STATE_FILE: &str = "state.toml";
/// The port corrections' file in the app's config directory (ADR 0016).
pub const PORTS_FILE: &str = "ports.toml";

/// The directory `name` under an XDG base directory: `xdg` when it is an absolute path, else
/// `home/fallback`; `None` when neither is usable.
#[must_use]
pub fn app_dir(
    xdg: Option<OsString>,
    home: Option<OsString>,
    fallback: &str,
    name: &str,
) -> Option<PathBuf> {
    let base = xdg
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            home.map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .map(|h| h.join(fallback))
        })?;
    Some(base.join(name))
}

/// One app's directories for this user (ADR 0009, ADR 0024): each frontend names its own, so the
/// name comes from the frontend's identity. `None` where neither the XDG variable nor `HOME` is
/// usable.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Dirs {
    /// The settings and the port corrections.
    pub config: Option<PathBuf>,
    /// The state, the activity and the journal of a rule-set change.
    pub state: Option<PathBuf>,
    /// The presets' drafts.
    pub data: Option<PathBuf>,
}

impl Dirs {
    /// The directories named `name` under this user's XDG base directories, from the environment.
    #[must_use]
    pub fn of(name: &str) -> Self {
        let var = std::env::var_os;
        Self::under(
            [
                var("XDG_CONFIG_HOME"),
                var("XDG_STATE_HOME"),
                var("XDG_DATA_HOME"),
            ],
            var("HOME"),
            name,
        )
    }

    /// The directories named `name` under `xdg` (`XDG_CONFIG_HOME`, `XDG_STATE_HOME` and
    /// `XDG_DATA_HOME`, in that order), each falling back to its place under `home`.
    #[must_use]
    pub fn under(xdg: [Option<OsString>; 3], home: Option<OsString>, name: &str) -> Self {
        let [config, state, data] = xdg;
        Self {
            config: app_dir(config, home.clone(), ".config", name),
            state: app_dir(state, home.clone(), ".local/state", name),
            data: app_dir(data, home, ".local/share", name),
        }
    }

    /// `settings.toml` in the config directory.
    #[must_use]
    pub fn settings(&self) -> Option<PathBuf> {
        self.config.as_ref().map(|dir| dir.join(SETTINGS_FILE))
    }

    /// `ports.toml` in the config directory.
    #[must_use]
    pub fn ports(&self) -> Option<PathBuf> {
        self.config.as_ref().map(|dir| dir.join(PORTS_FILE))
    }

    /// `state.toml` in the state directory.
    #[must_use]
    pub fn state(&self) -> Option<PathBuf> {
        self.state.as_ref().map(|dir| dir.join(STATE_FILE))
    }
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

/// The app's state between runs: what is one user's. The Paused hold and the active preset are the
/// Helper's (ADR 0025); a file from before that keeps its `hold` and `active-preset` keys, which
/// are read past and dropped at the next write.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct State {
    pub version: i64,
    /// The id of the preset an apply was moving to when it was left unfinished: finishing the
    /// change makes it the active preset, undoing it drops the note.
    pub applying_preset: Option<String>,
    /// The ids of the presets imported (#72) and not applied since: shown as "not reviewed". Kept
    /// here, not in the preset file, and dropped with the preset.
    pub unreviewed_presets: Vec<String>,
    /// The ids of the drafts made from a saved preset's copy (ADR 0022): only those are that
    /// preset's unsaved changes; any other file with a saved preset's id is a preset never saved.
    pub saved_drafts: Vec<String>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            version: Self::VERSION,
            applying_preset: None,
            unreviewed_presets: Vec::new(),
            saved_drafts: Vec::new(),
        }
    }
}

impl Document for State {
    const VERSION: i64 = 1;
}

impl State {
    /// Marks the preset `id` "not reviewed" (#72).
    pub fn mark_unreviewed(&mut self, id: &str) {
        if !self.unreviewed_presets.iter().any(|u| u == id) {
            self.unreviewed_presets.push(id.to_owned());
        }
    }

    /// Drops the "not reviewed" mark of `id`: it was applied or deleted.
    pub fn drop_unreviewed(&mut self, id: &str) {
        self.unreviewed_presets.retain(|u| u != id);
    }

    /// The preset `old` is now `new`, because Save gave a draft another id in the store (ADR
    /// 0020): the one an unfinished apply was moving to and the "not reviewed" mark (#72) follow
    /// it.
    pub fn moved(&mut self, old: &str, new: &str) {
        if self.applying_preset.as_deref() == Some(old) {
            self.applying_preset = Some(new.to_owned());
        }
        for id in &mut self.unreviewed_presets {
            if id == old {
                new.clone_into(id);
            }
        }
    }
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
    /// A stable name for the logs and for what the Helper answers: no UI text. A frontend matches the enum, not this.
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
    if version < 1 {
        return Err(Problem::Unreadable(format!("version {version}")));
    }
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

    /// Reads the file again, so a change another holder of the same file wrote is seen. A file
    /// that is not used (see [`Problem`]) is left as it is.
    pub fn refresh(&mut self) {
        if self.problem.is_none()
            && let Some(path) = &self.path
        {
            match fs::read_to_string(path) {
                Ok(text) => match parse::<T>(&text) {
                    Ok(value) => self.value = value,
                    Err(problem) => self.problem = Some(problem),
                },
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => self.problem = Some(Problem::Unreadable(e.to_string())),
            }
        }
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

impl<T: Document> File<T> {
    /// Changes one part of the document and writes it, starting from the file as it is on disk now:
    /// two holders of the same file (the presets and the active preset each keep one) then never
    /// write back each other's old values. A file that went missing starts from what this holder
    /// has; one that became unreadable is reported and left as it is.
    ///
    /// # Errors
    /// As [`File::save`].
    pub fn update(&mut self, change: impl FnOnce(&mut T)) -> Result<(), Problem> {
        self.refresh();
        let mut value = self.value.clone();
        change(&mut value);
        self.save(value)
    }
}

/// Makes each write's temp file name its own, for holders writing at the same moment.
static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Where a write to `path` lands: the file a symlink points to, even when that file does not
/// exist yet, so the link is kept.
fn resolve(path: &Path) -> PathBuf {
    let mut current = path.to_path_buf();
    for _ in 0..40 {
        if let Ok(real) = fs::canonicalize(&current) {
            return real;
        }
        match fs::read_link(&current) {
            Ok(link) => {
                current = current.parent().map_or(link.clone(), |dir| dir.join(&link));
            }
            Err(_) => return current,
        }
    }
    current
}

pub(crate) fn write_atomically(path: &Path, text: &str) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let target = resolve(path);
    if let Some(dir) = target.parent() {
        fs::create_dir_all(dir)?;
    }
    let dir = target.parent().unwrap_or_else(|| Path::new("."));
    let name = target.file_name().unwrap_or_default().to_string_lossy();
    let temp = dir.join(format!(
        ".{name}.{}.{}.tmp",
        std::process::id(),
        TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&temp)?;
    // From here the temp file is ours to remove.
    let written = (|| {
        if let Ok(meta) = fs::metadata(&target) {
            file.set_permissions(meta.permissions())?;
        }
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        fs::rename(&temp, &target)
    })();
    if let Err(e) = written {
        let _ = fs::remove_file(&temp);
        return Err(e);
    }
    // why: the file is replaced by now; failing the save over a directory that cannot be synced
    // would report an error for a write that happened.
    let _ = fs::File::open(dir).and_then(|d| d.sync_all());
    Ok(())
}
