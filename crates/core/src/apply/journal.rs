//! The journal of a rule-set change: what it started from and where it was going, kept on disk
//! until the change is done so a crash, a refused prompt or a vanished daemon in the middle can be
//! reconciled later (ADR 0004).
//!
//! It lives in the user's state directory (`XDG_STATE_HOME`, else `~/.local/state`), in a directory
//! named after the app. In the Flatpak the sandbox sets `XDG_STATE_HOME` to
//! `~/.var/app/<id>/.local/state`, which is writable and kept across updates (ADR 0005), so the same
//! lookup works there. It is a text file: a header, then `[old]` and `[target]` followed by one rule
//! per line, in the rule language.

use std::ffi::OsString;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::about;
use crate::rule::{Rule, parse_rule};

/// The journal's file name inside the app's state directory.
pub const FILE_NAME: &str = "rule-change.journal";

const HEADER: &str = "# usbguard-gui rule change journal, version 1";
const OLD: &str = "[old]";
const TARGET: &str = "[target]";

/// The rule set a change started from and the one it is moving to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Journal {
    pub old: Vec<Rule>,
    pub target: Vec<Rule>,
}

impl Journal {
    #[must_use]
    pub fn render(&self) -> String {
        let section = |name: &str, rules: &[Rule]| {
            let mut lines = vec![name.to_owned()];
            lines.extend(rules.iter().map(ToString::to_string));
            lines
        };
        let mut lines = vec![HEADER.to_owned()];
        lines.extend(section(OLD, &self.old));
        lines.extend(section(TARGET, &self.target));
        lines.push(String::new());
        lines.join("\n")
    }

    /// # Errors
    /// A message naming the line, for a file that is not a journal this version wrote.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut lines = text.lines().enumerate();
        if lines.next().map(|(_, l)| l) != Some(HEADER) {
            return Err("not a rule change journal".to_owned());
        }
        if lines.next().map(|(_, l)| l) != Some(OLD) {
            return Err("line 2: expected [old]".to_owned());
        }
        let (mut old, mut target, mut in_target) = (Vec::new(), Vec::new(), false);
        for (at, line) in lines {
            if line == TARGET && !in_target {
                in_target = true;
                continue;
            }
            let rule = parse_rule(line).map_err(|e| format!("line {}: {e}", at + 1))?;
            if in_target { &mut target } else { &mut old }.push(rule);
        }
        if !in_target {
            return Err("missing [target]".to_owned());
        }
        Ok(Self { old, target })
    }
}

/// Where the journal is kept. The caller gives the directory, so tests use a temporary one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Store {
    path: PathBuf,
}

impl Store {
    /// A store whose journal file is `dir/rule-change.journal`.
    #[must_use]
    pub fn at(dir: impl AsRef<Path>) -> Self {
        Self {
            path: dir.as_ref().join(FILE_NAME),
        }
    }

    /// The store in the user's state directory: `state_home` (`XDG_STATE_HOME`) when it is an
    /// absolute path, else `home/.local/state`, then the app's name. `None` when neither is usable.
    #[must_use]
    pub fn in_state_home(state_home: Option<OsString>, home: Option<OsString>) -> Option<Self> {
        let base = state_home
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| {
                home.map(PathBuf::from)
                    .filter(|p| p.is_absolute())
                    .map(|h| h.join(".local/state"))
            })?;
        Some(Self::at(base.join(about::NAME)))
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The journal, or `None` when there is none.
    ///
    /// # Errors
    /// A message for an unreadable or malformed file.
    pub fn read(&self) -> Result<Option<Journal>, String> {
        match fs::read_to_string(&self.path) {
            Ok(text) => Journal::parse(&text)
                .map(Some)
                .map_err(|e| format!("{}: {e}", self.path.display())),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(format!("{}: {e}", self.path.display())),
        }
    }

    /// Writes the journal, replacing any: to a temporary file, flushed, then renamed over it.
    ///
    /// # Errors
    /// A message when the directory or the file cannot be written.
    pub fn write(&self, journal: &Journal) -> Result<(), String> {
        let fail = |e: io::Error| format!("{}: {e}", self.path.display());
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir).map_err(fail)?;
        }
        let temp = self.path.with_extension("tmp");
        let mut file = fs::File::create(&temp).map_err(fail)?;
        file.write_all(journal.render().as_bytes()).map_err(fail)?;
        file.sync_all().map_err(fail)?;
        fs::rename(&temp, &self.path).map_err(fail)
    }

    /// Deletes the journal; no journal is not an error.
    ///
    /// # Errors
    /// A message when the file exists and cannot be deleted.
    pub fn remove(&self) -> Result<(), String> {
        match fs::remove_file(&self.path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(format!("{}: {e}", self.path.display())),
        }
    }
}
