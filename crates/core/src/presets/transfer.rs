//! Reading rule text from a file, importing a preset from one and exporting a preset to one
//! (#26), under one size cap that loading a preset file and raw rule text (#25) share (ADR 0015).
//!
//! Nothing here applies anything: an import only makes a preset, which the user reviews in the
//! diff when they apply it (#23).

use std::fmt;
use std::fs;
use std::io::{self, Read};
use std::path::Path;

use super::{Error, MAX_PRESETS, NAME_LIMIT, Presets, QUOTING};
use crate::devices::text::sanitize;
use crate::rule::{Document, Line, ParseError, SET_MAX_BYTES, SET_MAX_RULES};
use crate::store::{File, Problem, State, write_atomically};

/// The shared cap ([`SET_MAX_BYTES`], [`SET_MAX_RULES`]) as bytes.
const MAX_BYTES: u64 = SET_MAX_BYTES as u64;

/// The extension an exported preset gets: the one `USBGuard` reads in its rule folder
/// (`/etc/usbguard/rules.d/*.conf`).
pub const EXPORT_EXTENSION: &str = "conf";

/// What a file dialog offers to import: `USBGuard`'s rule files, which the words of the filter
/// (`Fixed::RuleFiles`) list too.
pub const IMPORT_PATTERNS: [&str; 2] = ["*.conf", "*.rules"];

/// What a file dialog offers to export to: the files [`EXPORT_EXTENSION`] names.
pub const EXPORT_PATTERNS: [&str; 1] = ["*.conf"];

/// Why a file or a text is not taken as a rule set.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImportError {
    /// The file cannot be opened or read; the text says why.
    Unreadable(String),
    /// A directory, a FIFO, a device or the like: only a regular file is read.
    NotRegular,
    /// More than [`SET_MAX_BYTES`].
    TooLarge,
    /// More than [`SET_MAX_RULES`] rules.
    TooManyRules,
    /// Not valid UTF-8.
    NotUtf8,
    /// A NUL byte: this is not rule text.
    Nul,
    /// A line that is not a rule; the first one, with where and what.
    Invalid(ParseError),
    /// The preset could not be made.
    Preset(Error),
}

impl fmt::Display for ImportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreadable(why) => write!(f, "The file cannot be read: {why}"),
            Self::NotRegular => f.write_str("Only a regular file can be read"),
            Self::TooLarge => write!(f, "The file is over {SET_MAX_BYTES} bytes"),
            Self::TooManyRules => write!(f, "There are more than {SET_MAX_RULES} rules"),
            Self::NotUtf8 => f.write_str("The file is not valid UTF-8 text"),
            Self::Nul => f.write_str("The file holds a NUL byte, so it is not rule text"),
            Self::Invalid(error) => write!(f, "Not a rule: {error}"),
            Self::Preset(error) => write!(f, "The preset cannot be made ({})", error.key()),
        }
    }
}

impl std::error::Error for ImportError {}

impl ImportError {
    /// The parser's or the system's own words: for `invalidRule` the line, column and token, for
    /// `unreadable` and `preset` why; else empty.
    #[must_use]
    pub fn detail(&self) -> String {
        match self {
            Self::Unreadable(why) => why.clone(),
            Self::Invalid(error) => error.to_string(),
            Self::Preset(error) => match error.detail() {
                detail if detail.is_empty() => error.key().to_owned(),
                detail => detail,
            },
            _ => String::new(),
        }
    }

    /// A stable name for the logs, which the KDE frontend's keys for its QML agree with: no UI
    /// text. A frontend decides by the session's `Problem`, not by this.
    #[must_use]
    pub const fn key(&self) -> &'static str {
        match self {
            Self::Unreadable(_) => "unreadable",
            Self::NotRegular => "notRegular",
            Self::TooLarge => "tooLarge",
            Self::TooManyRules => "tooManyRules",
            Self::NotUtf8 => "notUtf8",
            Self::Nul => "nul",
            Self::Invalid(_) => "invalidRule",
            Self::Preset(_) => "preset",
        }
    }
}

/// Opens `path` for reading without waiting for a writer (a FIFO would block the open).
fn open(path: &Path) -> io::Result<fs::File> {
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // why: O_NONBLOCK on Linux (x86, arm, riscv); std has no name for it and libc is not a dependency
        options.custom_flags(0o4000);
    }
    options.open(path)
}

/// Checks the shared cap on text that is already in memory: [`ImportError::TooLarge`],
/// [`ImportError::Nul`] and [`ImportError::TooManyRules`] (a rule is a line that is not blank or a
/// comment, understood or not).
///
/// # Errors
/// As above.
pub fn check_text(text: &str) -> Result<(), ImportError> {
    if text.len() as u64 > MAX_BYTES {
        return Err(ImportError::TooLarge);
    }
    if text.contains('\0') {
        return Err(ImportError::Nul);
    }
    Ok(())
}

/// Checks the rule count of a parsed document against [`SET_MAX_RULES`].
///
/// # Errors
/// [`ImportError::TooManyRules`].
pub fn check_rule_count(document: &Document) -> Result<(), ImportError> {
    let count = document
        .lines
        .iter()
        .filter(|l| matches!(l, Line::Rule(_) | Line::Disabled(_) | Line::Unparsed { .. }))
        .count();
    if count > SET_MAX_RULES {
        Err(ImportError::TooManyRules)
    } else {
        Ok(())
    }
}

/// Reads a rule file: a regular file (judged from the opened handle, not the path) of at most
/// [`SET_MAX_BYTES`], read no further than that, valid UTF-8 with no NUL.
///
/// # Errors
/// An [`ImportError`] saying which condition failed.
pub fn read_text(path: &Path) -> Result<String, ImportError> {
    let unreadable = |e: io::Error| ImportError::Unreadable(format!("{}: {e}", path.display()));
    let file = open(path).map_err(unreadable)?;
    let meta = file.metadata().map_err(unreadable)?;
    if !meta.is_file() {
        return Err(ImportError::NotRegular);
    }
    if meta.len() > MAX_BYTES {
        return Err(ImportError::TooLarge);
    }
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(unreadable)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(ImportError::TooLarge);
    }
    let text = String::from_utf8(bytes).map_err(|_| ImportError::NotUtf8)?;
    check_text(&text)?;
    Ok(text)
}

/// Parses rule text for an import: every line must be a rule, a comment or blank.
///
/// # Errors
/// [`ImportError::Invalid`] for the first line that is not, [`ImportError::TooManyRules`].
pub fn parse_strict(text: &str) -> Result<Document, ImportError> {
    let document = Document::parse_marked(text);
    if let Some((_, error)) = document.unparsed().next() {
        return Err(ImportError::Invalid(error.clone()));
    }
    check_rule_count(&document)?;
    Ok(document)
}

/// The text of a rule file with every rule in canonical form (comments and blanks as they are).
fn canonical(document: &Document) -> String {
    document.to_string()
}

/// A preset name from a file name: its stem cleaned as a prompt shows it (no control or invisible
/// characters, no quotes or parentheses, blanks folded) and cut to [`NAME_LIMIT`] characters;
/// `Imported` when nothing is left.
fn name_from(path: &Path) -> String {
    let stem = path
        .file_stem()
        .map_or_else(String::new, |s| s.to_string_lossy().into_owned());
    let unquoted: String = stem
        .chars()
        .map(|c| if QUOTING.contains(&c) { ' ' } else { c })
        .collect();
    let name = sanitize(&unquoted, NAME_LIMIT);
    if name.is_empty() {
        "Imported".to_owned()
    } else {
        name
    }
}

/// The file name a preset is exported under, which importing reads back as the same name: the
/// name with `/`, `\` and control characters made `-` and a leading dot dropped (no hidden file),
/// then `.conf`; `preset.conf` when nothing is left.
#[must_use]
pub fn export_file_name(name: &str) -> String {
    let cleaned: String = name
        .trim()
        .chars()
        .map(|c| {
            if c.is_control() || c == '/' || c == '\\' {
                '-'
            } else {
                c
            }
        })
        .collect();
    let stem = cleaned.trim_start_matches('.').trim();
    let stem = if stem.is_empty() { "preset" } else { stem };
    format!("{stem}.{EXPORT_EXTENSION}")
}

impl Presets {
    /// Makes a preset from a rule file and returns its id. The name is the file's stem; when a
    /// preset has it already, ` (2)`, ` (3)` and so on follow. The preset is never applied.
    ///
    /// # Errors
    /// [`ImportError`] from reading and parsing the file, or [`ImportError::Preset`] when it cannot
    /// be saved.
    pub fn import(&mut self, path: &Path) -> Result<String, ImportError> {
        let text = read_text(path)?;
        let document = parse_strict(&text)?;
        let base = name_from(path);
        let name = self.free_name(&base);
        self.create(&name, &canonical(&document))
            .map_err(ImportError::Preset)
    }

    /// [`Presets::import`], and the preset is marked "not reviewed" in `state` (#72) until its
    /// first apply. The import stands when the mark cannot be written; the problem is returned
    /// with the id.
    ///
    /// # Errors
    /// As [`Presets::import`].
    pub fn import_marked(
        &mut self,
        path: &Path,
        state: &mut File<State>,
    ) -> Result<(String, Option<Problem>), ImportError> {
        let id = self.import(path)?;
        let marked = state.update(|s| s.mark_unreviewed(&id)).err();
        Ok((id, marked))
    }

    /// A name no preset has: `base`, else `base 2`, `base 3`.. kept within [`NAME_LIMIT`] (no
    /// parentheses: a name may not have them, ADR 0022). After the presets there can be, `base`,
    /// which the save then refuses.
    fn free_name(&self, base: &str) -> String {
        if self.name_problem(base, None).is_none() {
            return base.to_owned();
        }
        (2..=MAX_PRESETS + 2)
            .map(|n| {
                let suffix = format!(" {n}");
                let room = NAME_LIMIT - suffix.chars().count();
                let head: String = base.chars().take(room).collect();
                format!("{}{suffix}", head.trim_end())
            })
            .find(|name| self.name_problem(name, None).is_none())
            .unwrap_or_else(|| base.to_owned())
    }

    /// Writes a preset to `path` as `USBGuard` rule text, atomically: its rules in canonical form,
    /// one per line, with its comments. A preset with a line the parser does not understand is not
    /// written: the file would not be rule text `USBGuard` reads.
    ///
    /// # Errors
    /// [`Error::NotFound`], [`Error::Unparsed`], or [`Error::Unwritable`] when the file cannot be
    /// written.
    pub fn export(&self, id: &str, path: &Path) -> Result<(), Error> {
        let preset = self.get(id).ok_or(Error::NotFound)?;
        match preset.unparsed_count() {
            0 => {}
            n => return Err(Error::Unparsed(n)),
        }
        let mut text = preset.text();
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        write_atomically(path, &text)
            .map_err(|e| Error::Unwritable(format!("{}: {e}", path.display())))
    }
}
