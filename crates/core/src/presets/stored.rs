//! The machine's saved presets (ADR 0020): `/var/lib/usbguard-gui/presets/<id>.toml`, one file
//! each in the format of ADR 0012 and ADR 0021, the directories owned by root with mode 0700 and the
//! files 0600. Only the helper reads and writes it, as root, and it parses only what root wrote.
//!
//! A store that is a symbolic link, is not owned by root or is writable by group or others is
//! refused whole ([`StoreError::Unsafe`]): something other than root could change what a name
//! stands for. One that others can only read or enter is made 0700 again. A file is opened without following a link and must be a regular file owned by root
//! that only root can write; one that is not, or does not read as a preset, is listed as damaged
//! with the reason, never applied and never rewritten. Writes go to a temporary file in the same
//! directory, flushed and renamed (ADR 0009); one a write left behind is removed before the next.
//! The store holds at most [`MAX_PRESETS`], and a listing reads no more than that. What it says of
//! a damaged file never quotes the file: only the kind of problem and where.
//!
//! why: the files are reached by path, not with `openat` on a held directory, because no one but
//! root can swap a part of the path: `/var/lib` is root's, and both directories are checked to be
//! root's own directories (not links) and closed to everyone else before each use, and a file is
//! opened with `O_NOFOLLOW`. Only root could race the checks, and root needs no race.
//!
//! Who may do what, and the prompts, are the helper's (`crate::protect`); this module only keeps the
//! files and decides what a save or a rename would write.

#[cfg(test)]
#[path = "stored_tests.rs"]
mod tests;

use std::ffi::OsStr;
use std::fmt;
use std::fs;
use std::io::{self, Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use super::{
    DIR, EXTENSION, ImportError, NameProblem, Preset, check_rule_count, check_text, file_text,
    free_id_by, name_problem_among, parse_file, valid_id,
};
use crate::rule::{self, DISABLED_MARKER, SET_MAX_BYTES, SET_MAX_RULES};
use crate::store::Problem;

/// The helper's state directory; the store is its `presets` directory.
pub const STATE_DIRECTORY: &str = "/var/lib/usbguard-gui";
/// The most presets the store holds, damaged files counted.
pub const MAX_PRESETS: usize = 100;
/// The cap of a preset file: the shared cap of rule text ([`SET_MAX_BYTES`]).
const MAX_BYTES: u64 = SET_MAX_BYTES as u64;

/// The end of a write's temporary file name.
const TEMP_SUFFIX: &str = ".tmp";

/// Makes each write's temporary file name its own.
static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Why the store did not do what was asked. Nothing was written in any case.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StoreError {
    /// The store is not one root alone can change (a symbolic link, another owner, writable by
    /// group or others, not a directory): nothing in it is used.
    Unsafe(String),
    /// The system's words.
    Io(String),
    /// An id a name never makes: it could name a file outside the store.
    InvalidId,
    /// No preset has this id.
    NotFound,
    /// The stored file is damaged: it is only ever deleted.
    Damaged(Problem),
    /// The name cannot be used.
    Name(NameProblem),
    /// A save of an existing preset under another name: a rename is its own call.
    NameDiffers,
    /// The store holds [`MAX_PRESETS`] already.
    Full,
    /// The rules are not a rule set the store takes; the text says why.
    Rules(String),
    /// The stored copy changed while the password prompt was open.
    Changed,
}

impl StoreError {
    /// A stable name, the start of the helper's error message.
    #[must_use]
    pub const fn key(&self) -> &'static str {
        match self {
            Self::Unsafe(_) => "unsafeStore",
            Self::Io(_) => "unwritable",
            Self::InvalidId => "invalidId",
            Self::NotFound => "notFound",
            Self::Damaged(_) => "damaged",
            Self::Name(NameProblem::Empty) => "emptyName",
            Self::Name(NameProblem::Invalid) => "invalidName",
            Self::Name(NameProblem::Taken) => "nameTaken",
            Self::NameDiffers => "nameDiffers",
            Self::Full => "full",
            Self::Rules(_) => "invalidRules",
            Self::Changed => "changed",
        }
    }

    /// The words that go with the key, if any.
    #[must_use]
    pub fn detail(&self) -> String {
        match self {
            Self::Unsafe(why) | Self::Io(why) | Self::Rules(why) => why.clone(),
            Self::Damaged(problem) => problem.detail(),
            Self::Full => MAX_PRESETS.to_string(),
            _ => String::new(),
        }
    }

    /// The key of the error a helper's message starts with, as [`fmt::Display`] writes it.
    #[must_use]
    pub fn key_of(message: &str) -> &str {
        message
            .split_once(':')
            .map_or(message, |(key, _)| key)
            .trim()
    }
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.key(), self.detail())
    }
}

impl std::error::Error for StoreError {}

/// One file of the store: the preset, or why it is damaged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: String,
    pub preset: Result<Preset, Problem>,
}

/// What a save writes, decided from a listing of the store.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saving {
    /// The id it is written under: the existing one, or a new one made from the name.
    pub id: String,
    /// The name it is written with: the stored one for an existing preset.
    pub name: String,
    /// The stored copy it replaces, `None` for a new preset.
    pub before: Option<Preset>,
}

/// The presets directory of a state directory, owned by `owner` (root, outside the tests).
#[derive(Clone, Debug)]
pub struct PresetStore {
    base: PathBuf,
    owner: u32,
}

fn io_error(path: &Path, error: &io::Error) -> StoreError {
    StoreError::Io(format!("{}: {error}", path.display()))
}

/// The id of a file name in the store; `None` for anything else in the directory (a temporary
/// file, notes).
fn id_of(name: &OsStr) -> Option<String> {
    let id = name.to_str()?.strip_suffix(&format!(".{EXTENSION}"))?;
    valid_id(id).then(|| id.to_owned())
}

impl PresetStore {
    #[must_use]
    pub fn new(base: impl Into<PathBuf>, owner: u32) -> Self {
        Self {
            base: base.into(),
            owner,
        }
    }

    /// The machine's store, `/var/lib/usbguard-gui/presets`, owned by root.
    #[must_use]
    pub fn system() -> Self {
        Self::new(STATE_DIRECTORY, 0)
    }

    /// The presets directory.
    #[must_use]
    pub fn dir(&self) -> PathBuf {
        self.base.join(DIR)
    }

    fn path(&self, id: &str) -> PathBuf {
        self.dir().join(format!("{id}.{EXTENSION}"))
    }

    /// Whether `path` is a directory of the store, judged without following a link; `false` when
    /// it does not exist.
    fn safe_dir(&self, path: &Path) -> Result<bool, StoreError> {
        let meta = match fs::symlink_metadata(path) {
            Ok(meta) => meta,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(io_error(path, &e)),
        };
        let shown = path.display();
        if meta.file_type().is_symlink() {
            return Err(StoreError::Unsafe(format!("{shown} is a symbolic link")));
        }
        if !meta.is_dir() {
            return Err(StoreError::Unsafe(format!("{shown} is not a directory")));
        }
        if meta.uid() != self.owner {
            return Err(StoreError::Unsafe(format!("{shown} is not owned by root")));
        }
        if meta.mode() & 0o022 != 0 {
            return Err(StoreError::Unsafe(format!(
                "{shown} is writable by group or others"
            )));
        }
        if meta.mode() & 0o077 != 0 {
            // others may read or enter it: close it, or refuse it
            fs::set_permissions(path, fs::Permissions::from_mode(0o700)).map_err(|e| {
                StoreError::Unsafe(format!(
                    "{shown} is open to others and cannot be closed: {e}"
                ))
            })?;
        }
        Ok(true)
    }

    /// Whether the store exists; a store that is not safe is an error.
    fn exists(&self) -> Result<bool, StoreError> {
        Ok(self.safe_dir(&self.base)? && self.safe_dir(&self.dir())?)
    }

    /// Makes the state directory and the presets directory where they are missing, mode 0700, as
    /// the helper does when the bus started it without systemd.
    fn ensure(&self) -> Result<(), StoreError> {
        for path in [self.base.clone(), self.dir()] {
            if self.safe_dir(&path)? {
                continue;
            }
            match fs::DirBuilder::new().mode(0o700).create(&path) {
                Ok(()) => {}
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(io_error(&path, &e)),
            }
            if !self.safe_dir(&path)? {
                return Err(StoreError::Io(format!("{} was not made", path.display())));
            }
        }
        self.remove_leftovers();
        Ok(())
    }

    /// Removes the temporary files of writes that never finished (the helper stopped midway).
    fn remove_leftovers(&self) {
        let Ok(entries) = fs::read_dir(self.dir()) else {
            return;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with('.') && name.ends_with(TEMP_SUFFIX) {
                // why: one that cannot be removed is only clutter; the next write uses another name
                let _ = fs::remove_file(entry.path());
            }
        }
    }

    /// Every preset file in the store, by id; an empty list when there is no store yet.
    ///
    /// # Errors
    /// [`StoreError::Unsafe`], or [`StoreError::Io`] when the directory cannot be listed.
    pub fn list(&self) -> Result<Vec<Entry>, StoreError> {
        if !self.exists()? {
            return Ok(Vec::new());
        }
        let dir = self.dir();
        let mut ids = Vec::new();
        for entry in fs::read_dir(&dir).map_err(|e| io_error(&dir, &e))? {
            let entry = entry.map_err(|e| io_error(&dir, &e))?;
            if let Some(id) = id_of(&entry.file_name()) {
                ids.push(id);
            }
        }
        // only root writes here, and never more than this; anything past it is not read
        ids.sort();
        ids.truncate(MAX_PRESETS);
        Ok(ids.iter().map(|id| self.entry(id)).collect())
    }

    /// The preset file `id`.
    ///
    /// # Errors
    /// [`StoreError::InvalidId`], [`StoreError::NotFound`], [`StoreError::Unsafe`] or
    /// [`StoreError::Io`].
    pub fn get(&self, id: &str) -> Result<Entry, StoreError> {
        if !valid_id(id) {
            return Err(StoreError::InvalidId);
        }
        if !self.exists()? {
            return Err(StoreError::NotFound);
        }
        let path = self.path(id);
        match fs::symlink_metadata(&path) {
            Ok(_) => Ok(self.entry(id)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Err(StoreError::NotFound),
            Err(e) => Err(io_error(&path, &e)),
        }
    }

    fn entry(&self, id: &str) -> Entry {
        let preset = self
            .read(&self.path(id))
            .and_then(|text| parse_file(&text, id).map_err(|p| unquoted(&p)));
        Entry {
            id: id.to_owned(),
            preset,
        }
    }

    /// The text of a preset file, opened without following a link: a regular file of at most
    /// [`MAX_BYTES`], owned by root and writable by nobody else.
    fn read(&self, path: &Path) -> Result<String, Problem> {
        let unreadable = |why: &str| Problem::Unreadable(why.to_owned());
        let file = fs::OpenOptions::new()
            .read(true)
            // a FIFO would block the open; a link is not followed
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(path)
            .map_err(|e| {
                if e.raw_os_error() == Some(libc::ELOOP) {
                    unreadable("it is a symbolic link")
                } else {
                    Problem::Unreadable(e.to_string())
                }
            })?;
        let meta = file
            .metadata()
            .map_err(|e| Problem::Unreadable(e.to_string()))?;
        if !meta.is_file() {
            return Err(unreadable("it is not a regular file"));
        }
        if meta.uid() != self.owner {
            return Err(unreadable("it is not owned by root"));
        }
        if meta.mode() & 0o022 != 0 {
            return Err(unreadable("it is writable by group or others"));
        }
        if meta.len() > MAX_BYTES {
            return Err(Problem::Unreadable(ImportError::TooLarge.to_string()));
        }
        let mut bytes = Vec::new();
        file.take(MAX_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| Problem::Unreadable(e.to_string()))?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err(Problem::Unreadable(ImportError::TooLarge.to_string()));
        }
        String::from_utf8(bytes).map_err(|_| Problem::Unreadable(ImportError::NotUtf8.to_string()))
    }

    /// Writes the preset `id` named `name` with `rules`, mode 0600, through a temporary file in
    /// the same directory that is flushed and renamed over the old one; makes the store first when
    /// there is none.
    ///
    /// # Errors
    /// [`StoreError::InvalidId`], [`StoreError::Unsafe`] or [`StoreError::Io`].
    pub fn write(&self, id: &str, name: &str, rules: &rule::Document) -> Result<(), StoreError> {
        if !valid_id(id) {
            return Err(StoreError::InvalidId);
        }
        self.ensure()?;
        let text = file_text(name, rules).map_err(StoreError::Io)?;
        let dir = self.dir();
        let temp = dir.join(format!(
            ".{id}.{EXTENSION}.{}.{}{TEMP_SUFFIX}",
            std::process::id(),
            TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&temp)
            .map_err(|e| io_error(&temp, &e))?;
        let written = (|| {
            file.write_all(text.as_bytes())?;
            file.sync_all()?;
            fs::rename(&temp, self.path(id))
        })();
        if let Err(e) = written {
            let _ = fs::remove_file(&temp);
            return Err(io_error(&self.path(id), &e));
        }
        // why: the file is replaced by now; a directory that cannot be synced does not undo that
        let _ = fs::File::open(&dir).and_then(|d| d.sync_all());
        Ok(())
    }

    /// Removes the preset file `id`, damaged or not.
    ///
    /// # Errors
    /// [`StoreError::InvalidId`], [`StoreError::NotFound`], [`StoreError::Unsafe`] or
    /// [`StoreError::Io`].
    pub fn remove(&self, id: &str) -> Result<(), StoreError> {
        if !valid_id(id) {
            return Err(StoreError::InvalidId);
        }
        if !self.exists()? {
            return Err(StoreError::NotFound);
        }
        let path = self.path(id);
        match fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Err(StoreError::NotFound),
            Err(e) => Err(io_error(&path, &e)),
        }
    }
}

/// Why a stored file is not a preset, without a word of the file: a parser's message can quote
/// it, and the helper passes this to any caller. Only where (line and column) is kept.
fn unquoted(problem: &Problem) -> Problem {
    match problem {
        Problem::Newer(version) => Problem::Newer(*version),
        Problem::Unreadable(why) | Problem::Unwritable(why) => {
            let at = |word: &str| {
                why.split(word).nth(1).and_then(|rest| {
                    let digits: String = rest
                        .trim_start()
                        .chars()
                        .take_while(char::is_ascii_digit)
                        .collect();
                    (!digits.is_empty()).then_some(digits)
                })
            };
            let place = match (at("line"), at("column")) {
                (Some(line), Some(column)) => format!(" (line {line}, column {column})"),
                (Some(line), None) => format!(" (line {line})"),
                _ => String::new(),
            };
            Problem::Unreadable(format!("it is not a preset file{place}"))
        }
    }
}

fn names_of<'a>(entries: &'a [Entry], except: Option<&'a str>) -> impl Iterator<Item = &'a str> {
    entries
        .iter()
        .filter(move |e| Some(e.id.as_str()) != except)
        .filter_map(|e| e.preset.as_ref().ok().map(Preset::name))
}

/// What saving `name` under `id` writes into the store `entries` lists. An empty `id` is a new
/// preset: its name must be free and its id is made from it, after the ids taken (damaged files
/// too). An existing preset keeps its id and its name: `name` must be the stored one.
///
/// # Errors
/// [`StoreError::Name`] and [`StoreError::Full`] for a new preset; [`StoreError::InvalidId`],
/// [`StoreError::NotFound`], [`StoreError::Damaged`] and [`StoreError::NameDiffers`] for an
/// existing one.
pub fn plan_save(entries: &[Entry], id: &str, name: &str) -> Result<Saving, StoreError> {
    if id.is_empty() {
        if let Some(problem) = name_problem_among(name, names_of(entries, None)) {
            return Err(StoreError::Name(problem));
        }
        if entries.len() >= MAX_PRESETS {
            return Err(StoreError::Full);
        }
        return Ok(Saving {
            id: free_id_by(name, |id| entries.iter().any(|e| e.id == id)),
            name: name.trim().to_owned(),
            before: None,
        });
    }
    let stored = stored(entries, id)?;
    if stored.name() != name.trim() {
        return Err(StoreError::NameDiffers);
    }
    Ok(Saving {
        id: id.to_owned(),
        name: stored.name().to_owned(),
        before: Some(stored.clone()),
    })
}

/// The stored preset `id` that renaming it to `name` rewrites.
///
/// # Errors
/// [`StoreError::InvalidId`], [`StoreError::NotFound`], [`StoreError::Damaged`] or
/// [`StoreError::Name`] when another preset has the name.
pub fn plan_rename<'a>(
    entries: &'a [Entry],
    id: &str,
    name: &str,
) -> Result<&'a Preset, StoreError> {
    let stored = stored(entries, id)?;
    match name_problem_among(name, names_of(entries, Some(id))) {
        Some(problem) => Err(StoreError::Name(problem)),
        None => Ok(stored),
    }
}

/// The preset `id` in `entries`, when it is there and readable.
///
/// # Errors
/// [`StoreError::InvalidId`], [`StoreError::NotFound`] or [`StoreError::Damaged`].
pub fn stored<'a>(entries: &'a [Entry], id: &str) -> Result<&'a Preset, StoreError> {
    if !valid_id(id) {
        return Err(StoreError::InvalidId);
    }
    let entry = entries
        .iter()
        .find(|e| e.id == id)
        .ok_or(StoreError::NotFound)?;
    entry
        .preset
        .as_ref()
        .map_err(|problem| StoreError::Damaged(problem.clone()))
}

/// The rule text a save carries (ADR 0021: a disabled rule as a `# off: ` comment), read as the
/// store takes it. The caps come first, on the text as it is: at most [`SET_MAX_BYTES`], no NUL,
/// and at most [`SET_MAX_RULES`] lines that are rules or disabled rules, counted before any is
/// parsed. Then every line must be a rule, a comment or blank.
///
/// # Errors
/// [`StoreError::Rules`] with the reason.
pub fn parse_rules(text: &str) -> Result<rule::Document, StoreError> {
    let refused = |e: ImportError| StoreError::Rules(e.to_string());
    check_text(text).map_err(refused)?;
    let lines = text
        .lines()
        .filter(|line| {
            let line = line.trim();
            !line.is_empty() && (!line.starts_with('#') || line.starts_with(DISABLED_MARKER))
        })
        .count();
    if lines > SET_MAX_RULES {
        return Err(refused(ImportError::TooManyRules));
    }
    let document = rule::Document::parse_marked(text);
    if let Some((_, error)) = document.unparsed().next() {
        return Err(refused(ImportError::Invalid(error.clone())));
    }
    check_rule_count(&document).map_err(refused)?;
    Ok(document)
}
