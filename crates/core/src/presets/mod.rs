//! Presets: named, complete rule sets the app keeps for one user (ADR 0012).
//!
//! A preset is one TOML file, `<id>.toml`, in the `presets` directory of the app's data directory
//! (`$XDG_DATA_HOME/<name>`, else `~/.local/share/<name>`, the name being the frontend's;
//! ADR 0009 and ADR 0024 name the directory, ADR 0012 the layout). It carries a `version` like every file the app keeps, the
//! preset's `name` and its `rules` as the text of a rule file. Version 2 (ADR 0021) adds `disabled`,
//! the disabled rules, which stay in the preset and are never applied. The text goes through
//! [`crate::rule::Document`], so a comment or a line the model does not understand (a clause a newer
//! `USBGuard` added) is kept as written, and the rules come out in canonical form.
//!
//! One file per preset keeps a damaged one from hiding the others. A file that cannot be read, is
//! not a preset this version knows or was written by a newer one is listed in [`Presets::damaged`]
//! with the reason and is never read as empty, rewritten or deleted by this module: its id is
//! taken, so no new preset can reuse the path. The id is the file's name and never changes, so a
//! rename only rewrites the file and a reference to a preset (the active one, #23) survives it.
//!
//! The daemon knows nothing of presets: this module reads and writes files and never calls it,
//! except [`from_connected`], which only lists devices.

// why: the root helper runs this module; a panic there is a denial of service
#![cfg_attr(not(test), deny(clippy::indexing_slicing))]

mod edit;
mod listing;
mod name_dialog;
mod offer;
mod stored;
#[cfg(test)]
mod tests;
mod transfer;

pub use listing::{Busy, ListRow, SaveAllLines, SaveLines, SaveReview};
pub use name_dialog::{NameCheck, NameDialog, NameMode};
pub use offer::{ApplyContext, ApplyFacts, ApplyHint, ApplyOffer};
pub use stored::{
    Entry, MAX_PRESETS, PresetStore, STATE_DIRECTORY, Saving, StoreError, parse_rules, plan_rename,
    plan_save, stored,
};
pub use transfer::{
    EXPORT_EXTENSION, EXPORT_PATTERNS, IMPORT_PATTERNS, ImportError, check_rule_count, check_text,
    export_file_name, parse_strict, read_text,
};

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::daemon::{Daemon, Device, DeviceTarget, Result as DaemonResult};
use crate::devices::text::sanitize;
use crate::policy::{Options, generate_from};
use crate::rule::{self, Rule, Target};
use crate::store::{self, Dirs, File, Problem, State, write_atomically};

/// The directory of the presets inside the app's data directory.
pub const DIR: &str = "presets";
/// The extension of a preset file; anything else in the directory is not one.
pub const EXTENSION: &str = "toml";
/// The longest name, in characters.
pub const NAME_LIMIT: usize = 100;
/// The longest id a name makes (a file name); a suffix may follow.
const ID_LIMIT: usize = 40;

/// The presets directory in the app's data directory.
#[must_use]
pub fn presets_dir(dirs: &Dirs) -> Option<PathBuf> {
    dirs.data.as_ref().map(|dir| dir.join(DIR))
}

/// What a preset file holds.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
struct PresetFile {
    version: i64,
    name: String,
    /// The enabled lines of the rule file; a disabled rule is not in it.
    rules: String,
    /// Version 2: the disabled rules, each with its place among all the lines.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    disabled: Vec<DisabledRule>,
}

/// A disabled rule in a preset file.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct DisabledRule {
    /// The line it has when the disabled rules are put back, from 0.
    line: usize,
    rule: String,
}

/// The version a preset file without disabled rules has: older apps read it.
const VERSION_PLAIN: i64 = 1;

impl store::Document for PresetFile {
    /// The newest version this one reads: 2 added `disabled` ([ADR 0021](../../../docs/adr/0021-disabled-rules-in-presets.md)).
    const VERSION: i64 = 2;
}

/// A named, complete rule set.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preset {
    id: String,
    name: String,
    rules: rule::Document,
}

impl Preset {
    /// A preset from its rule text, read with the `# off: ` form of a disabled rule
    /// ([`rule::Document::parse_marked`]): what the helper's `ReadPreset` answers.
    #[must_use]
    pub fn from_text(id: &str, name: &str, text: &str) -> Self {
        Self {
            id: id.to_owned(),
            name: name.to_owned(),
            rules: rule::Document::parse_marked(text),
        }
    }

    /// The file's name without its extension; never changes.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }

    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The rule file as lines: rules, and the comments, blanks and unparsed lines kept with them.
    #[must_use]
    pub const fn document(&self) -> &rule::Document {
        &self.rules
    }

    /// The rules the model understands, in order, without the disabled ones: what applying the
    /// preset writes.
    pub fn rules(&self) -> impl Iterator<Item = &Rule> {
        self.rules.rules()
    }

    /// How many rules are enabled, which is what applying the preset writes.
    #[must_use]
    pub fn rule_count(&self) -> usize {
        self.rules.rules().count()
    }

    /// The broad rules among the enabled ones (#72), in order.
    #[must_use]
    pub fn broad_rules(&self) -> Vec<rule::BroadRule> {
        rule::broad_rules(self.rules())
    }

    /// How many rules are disabled: kept in the preset, never applied.
    #[must_use]
    pub fn disabled_count(&self) -> usize {
        self.rules.disabled_count()
    }

    /// Enabled and disabled rules.
    #[must_use]
    pub fn entry_count(&self) -> usize {
        self.rules.entries().count()
    }

    /// How many lines the model does not understand: they are kept and written back as they are.
    #[must_use]
    pub fn unparsed_count(&self) -> usize {
        self.rules.unparsed().count()
    }

    /// The rule file as text, a disabled rule as a `# off: ` comment ([`rule::DISABLED_MARKER`]):
    /// what the text view shows and an export writes.
    #[must_use]
    pub fn text(&self) -> String {
        self.rules.to_string()
    }
}

/// A preset file that is not used, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Damaged {
    pub id: String,
    pub path: PathBuf,
    pub problem: Problem,
    /// A file of the helper's store (ADR 0020), which only the helper deletes; else a file of
    /// this user's.
    pub saved: bool,
}

/// The presets the helper's store holds, as the app read them through the helper (ADR 0020).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Saved {
    /// Sorted by name.
    pub presets: Vec<Preset>,
    pub damaged: Vec<Damaged>,
}

/// Why a name is not accepted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NameProblem {
    /// Nothing but blanks.
    Empty,
    /// More than [`NAME_LIMIT`] characters, or one that a prompt would not show as it is: a control
    /// or invisible character (a zero-width space, a direction mark), whitespace other than single
    /// spaces between words, or the quotes and parentheses the prompt's sentence uses (ADR 0022).
    Invalid,
    /// Another preset has it (compared without regard to case).
    Taken,
}

/// Why a change was not made. Nothing was written in any case.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    Name(NameProblem),
    /// No preset has this id (it may have been removed meanwhile).
    NotFound,
    /// The file or the directory cannot be written; the text says why.
    Unwritable(String),
    /// The preset has this many lines the parser does not understand, so it is not rule text
    /// `USBGuard` reads: it is not exported.
    Unparsed(usize),
}

impl Error {
    /// A stable name for the logs, which the KDE frontend's keys for its QML agree with: no UI
    /// text. A frontend decides by the session's `Problem`, not by this.
    #[must_use]
    pub const fn key(&self) -> &'static str {
        match self {
            Self::Name(NameProblem::Empty) => "emptyName",
            Self::Name(NameProblem::Invalid) => "invalidName",
            Self::Name(NameProblem::Taken) => "nameTaken",
            Self::NotFound => "notFound",
            Self::Unwritable(_) => "unwritable",
            Self::Unparsed(_) => "unparsed",
        }
    }

    /// The system's own words, for `unwritable`; the number of lines, for `unparsed`.
    #[must_use]
    pub fn detail(&self) -> String {
        match self {
            Self::Unwritable(why) => why.clone(),
            Self::Unparsed(n) => n.to_string(),
            _ => String::new(),
        }
    }
}

/// The presets of one user, read from a directory, and with the helper's store the machine's saved
/// presets (ADR 0020).
///
/// Without a store the files are the presets (ADR 0012). With one, a file is a **draft**: unsaved
/// changes to the saved preset of the same id, or a preset that was never saved. The list then
/// holds each saved preset, as its draft when it has one, and the drafts of presets not saved yet;
/// what is applied is always the saved copy ([`Presets::saved_copy`]).
#[derive(Clone, Debug)]
pub struct Presets {
    dir: Option<PathBuf>,
    items: Vec<Preset>,
    damaged: Vec<Damaged>,
    problem: Option<Problem>,
    /// The store's presets; `None` without a store.
    saved: Option<Vec<Preset>>,
    /// The ids that have a file in the data directory.
    drafts: Vec<String>,
    /// The state file, which notes the drafts made from a saved copy (ADR 0022).
    state: Option<PathBuf>,
    /// Whether the saved presets are known; `false` while they are read or could not be.
    known: bool,
}

impl Presets {
    /// Reads every preset file in `dir`, sorted by name. A missing directory is an empty list;
    /// `None` (no home directory) is one too, and nothing can then be saved.
    #[must_use]
    pub fn open(dir: Option<PathBuf>) -> Self {
        let mut this = Self {
            dir,
            items: Vec::new(),
            damaged: Vec::new(),
            problem: None,
            saved: None,
            drafts: Vec::new(),
            state: None,
            known: true,
        };
        let Some(dir) = this.dir.clone() else {
            this.problem = Some(Problem::Unwritable("no home directory".to_owned()));
            return this;
        };
        match fs::read_dir(&dir) {
            Ok(entries) => {
                for entry in entries {
                    match entry {
                        Ok(entry) => this.read(&entry.path()),
                        Err(e) => {
                            this.problem =
                                Some(Problem::Unreadable(format!("{}: {e}", dir.display())));
                        }
                    }
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => {
                this.problem = Some(Problem::Unreadable(format!("{}: {e}", dir.display())));
            }
        }
        this.drafts = this.items.iter().map(|p| p.id.clone()).collect();
        this.sort();
        this
    }

    /// Reads the drafts in `dir` over the store's presets `saved` (ADR 0020); `None` is no
    /// store, as [`Presets::open`]. A draft of a saved preset keeps the stored name: a rename goes
    /// through the store.
    ///
    /// A file is the draft of the saved preset of its id only when `state` notes that it was made
    /// from that saved copy (ADR 0022). Any other file with a saved preset's id (one left from before
    /// the store, one another program put there) is a preset never saved: it is moved to an id of
    /// its own, so Save makes it a new preset and never passes it off as changes to another.
    #[must_use]
    pub fn open_with(dir: Option<PathBuf>, saved: Option<Saved>, state: Option<PathBuf>) -> Self {
        let mut this = Self::open(dir);
        this.state = state;
        let Some(saved) = saved else {
            return this;
        };
        let noted = File::<State>::open(this.state.clone())
            .value()
            .saved_drafts
            .clone();
        let mut drafts = std::mem::take(&mut this.items);
        this.saved = Some(saved.presets.clone());
        for draft in &mut drafts {
            if this.is_saved(&draft.id) && !noted.contains(&draft.id) {
                this.set_apart(draft);
            }
        }
        drafts.retain(|d| !d.id.is_empty());
        this.drafts = drafts.iter().map(|d| d.id.clone()).collect();
        // a note whose draft is gone would bless a file that appears there later
        if noted.iter().any(|id| !this.drafts.contains(id)) {
            let kept: Vec<String> = noted
                .into_iter()
                .filter(|id| this.drafts.contains(id))
                .collect();
            this.update_state(|s| s.saved_drafts = kept);
        }
        for preset in &saved.presets {
            let shown = drafts.iter().find(|d| d.id == preset.id).map_or_else(
                || preset.clone(),
                |draft| Preset {
                    name: preset.name.clone(),
                    ..draft.clone()
                },
            );
            this.items.push(shown);
        }
        this.items.extend(
            drafts
                .into_iter()
                .filter(|d| !saved.presets.iter().any(|p| p.id == d.id)),
        );
        this.damaged.extend(saved.damaged);
        this.sort();
        this
    }

    /// As [`Presets::open_with`] while the store's presets are not known (they are being read, or
    /// the read failed): nothing is saved, so nothing is applied or saved, and a saved preset that
    /// is not listed is not gone ([`Presets::store_known`]).
    #[must_use]
    pub fn open_unknown(dir: Option<PathBuf>, state: Option<PathBuf>) -> Self {
        let mut this = Self::open_with(dir, Some(Saved::default()), state);
        this.known = false;
        this
    }

    /// Whether every preset there is, is listed: `false` while the store's presets are not known.
    #[must_use]
    pub const fn store_known(&self) -> bool {
        self.known
    }

    /// Moves a file that has a saved preset's id but was not made from it to an id no preset, file
    /// or saved preset has. A file that cannot be moved is listed with the damaged files, never
    /// shown as the saved preset's draft.
    fn set_apart(&mut self, draft: &mut Preset) {
        let new = self.free_id(&draft.name);
        let moved = self
            .path_of(&draft.id)
            .and_then(|from| Ok((from, self.path_of(&new)?)))
            .and_then(|(from, to)| {
                fs::rename(&from, &to)
                    .map_err(|e| Error::Unwritable(format!("{}: {e}", from.display())))
            });
        match moved {
            Ok(()) => draft.id = new,
            Err(error) => {
                self.damaged.push(Damaged {
                    id: draft.id.clone(),
                    path: self.path_of(&draft.id).unwrap_or_default(),
                    problem: Problem::Unreadable(format!(
                        "it has the id of a saved preset and cannot be moved: {}",
                        error.detail()
                    )),
                    saved: false,
                });
                // why: an empty id matches nothing; the caller drops it, so it is only in the damaged list
                draft.id = String::new();
            }
        }
    }

    /// Changes the state file; a change that cannot be written is left out.
    fn update_state(&self, change: impl FnOnce(&mut State)) {
        if self.state.is_some() {
            // why: a draft that is not noted is only taken for a preset never saved, the safe side
            let _ = File::<State>::open(self.state.clone()).update(change);
        }
    }

    fn sort(&mut self) {
        self.items
            .sort_by_cached_key(|p| (p.name.to_lowercase(), p.id.clone()));
        self.damaged.sort_by(|a, b| a.id.cmp(&b.id));
    }

    /// Whether the helper's store holds the saved presets, so a file here is a draft (ADR 0020).
    #[must_use]
    pub const fn has_store(&self) -> bool {
        self.saved.is_some()
    }

    /// Whether the store holds the preset `id`.
    #[must_use]
    pub fn is_saved(&self, id: &str) -> bool {
        self.saved
            .as_ref()
            .is_some_and(|saved| saved.iter().any(|p| p.id == id))
    }

    /// Whether the preset `id` has a draft: changes not saved yet, or it was never saved. Never
    /// without a store.
    #[must_use]
    pub fn unsaved(&self, id: &str) -> bool {
        self.has_store() && self.drafts.iter().any(|d| d == id)
    }

    /// The copy of the preset `id` that applying writes: the store's with a store (none for a
    /// preset never saved), else the file.
    #[must_use]
    pub fn saved_copy(&self, id: &str) -> Option<&Preset> {
        match &self.saved {
            Some(saved) => saved.iter().find(|p| p.id == id),
            None => self.get(id),
        }
    }

    /// The presets [`Presets::saved_copy`] gives: what can be applied.
    pub fn saved_copies(&self) -> impl Iterator<Item = &Preset> {
        self.items.iter().filter_map(|p| self.saved_copy(&p.id))
    }

    /// What Save sends to the store for the draft `id`: the id (empty for a preset never saved),
    /// the name and the rule text with disabled rules as `# off: ` comments (ADR 0021).
    #[must_use]
    pub fn save_request(&self, id: &str) -> Option<(String, String, String)> {
        let draft = self.get(id).filter(|_| self.unsaved(id))?;
        let sent = if self.is_saved(id) { id } else { "" };
        Some((sent.to_owned(), draft.name.clone(), draft.text()))
    }

    /// Removes the draft of `id`, after Save took it into the store or to drop its changes. A
    /// preset that is saved stays listed as stored; one that is not goes.
    ///
    /// # Errors
    /// [`Error::NotFound`] when it has no draft, [`Error::Unwritable`] when the file cannot be
    /// removed.
    pub fn discard(&mut self, id: &str) -> Result<(), Error> {
        if !self.drafts.iter().any(|d| d == id) {
            return Err(Error::NotFound);
        }
        self.remove_file(id)?;
        self.drafts.retain(|d| d != id);
        self.update_state(|s| s.saved_drafts.retain(|d| d != id));
        self.remove_entry(id);
        if let Some(copy) = self.saved_copy(id).cloned() {
            self.insert(copy);
        }
        Ok(())
    }

    /// After Save took `sent` (the text [`Presets::save_request`] gave) into the store as `new`:
    /// the draft `old` goes when it is still that text. When it was edited while the password
    /// prompt was open it stays, as unsaved changes to the saved preset `new` (moved to that id
    /// if the store gave another). Returns whether the draft went.
    ///
    /// # Errors
    /// [`Error::NotFound`] when there is no draft `old`, [`Error::Unwritable`].
    pub fn discard_if(&mut self, old: &str, new: &str, sent: &str) -> Result<bool, Error> {
        let draft = self
            .get(old)
            .filter(|_| self.drafts.iter().any(|d| d == old))
            .cloned()
            .ok_or(Error::NotFound)?;
        if draft.text() == sent {
            self.discard(old)?;
            return Ok(true);
        }
        if old != new {
            let from = self.path_of(old)?;
            let to = self.path_of(new)?;
            if to.exists() {
                return Err(Error::Unwritable(format!("{} exists", to.display())));
            }
            fs::rename(&from, &to)
                .map_err(|e| Error::Unwritable(format!("{}: {e}", from.display())))?;
            self.drafts.retain(|d| d != old);
            self.drafts.push(new.to_owned());
            self.remove_entry(old);
            self.insert(Preset {
                id: new.to_owned(),
                ..draft
            });
        }
        let (old, new) = (old.to_owned(), new.to_owned());
        self.update_state(|s| {
            s.saved_drafts.retain(|d| *d != old);
            if !s.saved_drafts.contains(&new) {
                s.saved_drafts.push(new);
            }
        });
        Ok(false)
    }

    fn read(&mut self, path: &Path) {
        if path.extension().is_none_or(|e| e != EXTENSION) || path.is_dir() {
            return;
        }
        let Some(id) = path.file_stem().map(|s| s.to_string_lossy().into_owned()) else {
            return;
        };
        match load(path, &id) {
            Ok(preset) => self.items.push(preset),
            Err(problem) => self.damaged.push(Damaged {
                id,
                path: path.to_owned(),
                problem,
                saved: false,
            }),
        }
    }

    /// The presets, sorted by name.
    #[must_use]
    pub fn presets(&self) -> &[Preset] {
        &self.items
    }

    #[must_use]
    pub fn get(&self, id: &str) -> Option<&Preset> {
        self.items.iter().find(|p| p.id == id)
    }

    /// The files that are not used, by id.
    #[must_use]
    pub fn damaged(&self) -> &[Damaged] {
        &self.damaged
    }

    /// Why the directory as a whole is not usable (it cannot be listed, or there is none), if so.
    #[must_use]
    pub const fn problem(&self) -> Option<&Problem> {
        self.problem.as_ref()
    }

    #[must_use]
    pub fn dir(&self) -> Option<&Path> {
        self.dir.as_deref()
    }

    /// Why `name` cannot be given to a preset, if it cannot; `except` is the preset being renamed,
    /// which may keep its own name.
    #[must_use]
    pub fn name_problem(&self, name: &str, except: Option<&str>) -> Option<NameProblem> {
        name_problem_among(
            name,
            self.items
                .iter()
                .filter(|p| Some(p.id.as_str()) != except)
                .map(|p| p.name.as_str()),
        )
    }

    /// Makes a preset from the text of a rule file (empty: no rules) and returns its id.
    ///
    /// # Errors
    /// [`Error::Name`], or [`Error::Unwritable`] when it cannot be saved.
    pub fn create(&mut self, name: &str, rules: &str) -> Result<String, Error> {
        let name = self.checked_name(name, None)?;
        let preset = Preset {
            id: self.free_id(&name),
            name,
            rules: rule::Document::parse_marked(rules),
        };
        self.write(&preset)?;
        let id = preset.id.clone();
        self.insert(preset);
        Ok(id)
    }

    /// Makes a preset that allows the devices now connected (see [`from_connected`]).
    ///
    /// # Errors
    /// As [`Presets::create`].
    pub fn create_from_devices(&mut self, name: &str, devices: &[Device]) -> Result<String, Error> {
        self.create(name, &rules_text(&rules_for_devices(devices)))
    }

    /// Gives a preset another name; its file, id and rules stay.
    ///
    /// # Errors
    /// [`Error::NotFound`], [`Error::Name`] or [`Error::Unwritable`].
    pub fn rename(&mut self, id: &str, name: &str) -> Result<(), Error> {
        let name = self.checked_name(name, Some(id))?;
        let mut preset = self.get(id).cloned().ok_or(Error::NotFound)?;
        preset.name = name;
        self.write(&preset)?;
        self.remove_entry(id);
        self.insert(preset);
        Ok(())
    }

    /// Copies a preset under another name and returns the copy's id.
    ///
    /// # Errors
    /// [`Error::NotFound`], [`Error::Name`] or [`Error::Unwritable`].
    pub fn duplicate(&mut self, id: &str, name: &str) -> Result<String, Error> {
        let name = self.checked_name(name, None)?;
        let original = self.get(id).ok_or(Error::NotFound)?;
        let copy = Preset {
            id: self.free_id(&name),
            name,
            rules: original.rules.clone(),
        };
        self.write(&copy)?;
        let id = copy.id.clone();
        self.insert(copy);
        Ok(id)
    }

    /// Deletes a preset's file. A file that is already gone is fine.
    ///
    /// # Errors
    /// [`Error::NotFound`] or [`Error::Unwritable`].
    pub fn delete(&mut self, id: &str) -> Result<(), Error> {
        self.get(id).ok_or(Error::NotFound)?;
        self.remove_file(id)?;
        self.drafts.retain(|d| d != id);
        self.update_state(|s| s.saved_drafts.retain(|d| d != id));
        self.remove_entry(id);
        if let Some(saved) = &mut self.saved {
            saved.retain(|p| p.id != id);
        }
        Ok(())
    }

    fn remove_file(&self, id: &str) -> Result<(), Error> {
        let path = self.path_of(id)?;
        match fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(Error::Unwritable(format!("{}: {e}", path.display()))),
        }
    }

    /// [`Presets::delete`], and the preset's "not reviewed" mark in `state` goes with it. The
    /// deletion stands when the mark cannot be dropped; the problem is returned.
    ///
    /// # Errors
    /// As [`Presets::delete`].
    pub fn delete_unmarking(
        &mut self,
        id: &str,
        state: &mut File<State>,
    ) -> Result<Option<Problem>, Error> {
        self.delete(id)?;
        Ok(state.update(|s| s.drop_unreviewed(id)).err())
    }

    fn checked_name(&self, name: &str, except: Option<&str>) -> Result<String, Error> {
        match self.name_problem(name, except) {
            Some(problem) => Err(Error::Name(problem)),
            None => Ok(name.trim().to_owned()),
        }
    }

    fn path_of(&self, id: &str) -> Result<PathBuf, Error> {
        self.dir
            .as_ref()
            .map(|dir| dir.join(format!("{id}.{EXTENSION}")))
            .ok_or_else(|| Error::Unwritable("no home directory".to_owned()))
    }

    /// An id no preset, no damaged file and no file on disk has.
    fn free_id(&self, name: &str) -> String {
        free_id_by(name, |id| {
            self.items.iter().any(|p| p.id == id)
                || self.saved.iter().flatten().any(|p| p.id == id)
                || self.damaged.iter().any(|d| d.id == id)
                || self.path_of(id).is_ok_and(|path| path.exists())
        })
    }

    fn write(&mut self, preset: &Preset) -> Result<(), Error> {
        let path = self.path_of(&preset.id)?;
        let text = file_text(&preset.name, &preset.rules).map_err(Error::Unwritable)?;
        // the first edit of a saved preset makes its draft: noted before the file is there, so a
        // file is never a saved preset's draft without the note
        if self.is_saved(&preset.id) && !self.drafts.contains(&preset.id) {
            let id = preset.id.clone();
            self.update_state(|s| {
                if !s.saved_drafts.contains(&id) {
                    s.saved_drafts.push(id);
                }
            });
        }
        write_atomically(&path, &text)
            .map_err(|e| Error::Unwritable(format!("{}: {e}", path.display())))?;
        if !self.drafts.contains(&preset.id) {
            self.drafts.push(preset.id.clone());
        }
        Ok(())
    }

    fn insert(&mut self, preset: Preset) {
        let key = (preset.name.to_lowercase(), preset.id.clone());
        let at = self
            .items
            .partition_point(|p| (p.name.to_lowercase(), p.id.clone()) < key);
        self.items.insert(at, preset);
    }

    fn remove_entry(&mut self, id: &str) {
        self.items.retain(|p| p.id != id);
    }
}

/// The text of a preset file named `name` that holds `rules`: version 1 without a disabled rule,
/// 2 with one (ADR 0021).
///
/// # Errors
/// The serializer's words, which a preset never causes.
fn file_text(name: &str, rules: &rule::Document) -> Result<String, String> {
    let (enabled, disabled) = rules.split_disabled();
    let file = PresetFile {
        version: if disabled.is_empty() {
            VERSION_PLAIN
        } else {
            <PresetFile as store::Document>::VERSION
        },
        name: name.to_owned(),
        rules: enabled.to_string(),
        disabled: disabled
            .into_iter()
            .map(|(line, rule)| DisabledRule {
                line,
                rule: rule.to_string(),
            })
            .collect(),
    };
    toml::to_string(&file).map_err(|e| e.to_string())
}

/// Whether `id` is one a name makes (`slug`, with a number after it): ASCII lower-case letters,
/// digits and hyphens, so it names a file in the presets directory and nothing else.
#[must_use]
pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= ID_LIMIT + 11
        && !id.starts_with('-')
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// What a name may not hold because the prompt puts it inside “ ” and its counts inside ( ): a
/// name with them could close its own quotes and write the rest of the sentence (ADR 0022).
pub(super) const QUOTING: [char; 5] = ['“', '”', '"', '(', ')'];

/// Why `name` cannot be given to a preset among presets named `taken`, if it cannot.
pub(crate) fn name_problem_among<'a>(
    name: &str,
    mut taken: impl Iterator<Item = &'a str>,
) -> Option<NameProblem> {
    let name = name.trim();
    if name.is_empty() {
        return Some(NameProblem::Empty);
    }
    // the prompt shows a name cleaned (ADR 0022): one that cleaning changes could read as another
    if name.chars().count() > NAME_LIMIT
        || sanitize(name, NAME_LIMIT) != name
        || name.contains(QUOTING)
    {
        return Some(NameProblem::Invalid);
    }
    let lower = name.to_lowercase();
    taken
        .any(|other| sanitize(other, NAME_LIMIT).to_lowercase() == lower)
        .then_some(NameProblem::Taken)
}

/// The first of `slug(name)`, `slug(name)-2`, `-3`.. that `taken` says is free.
fn free_id_by(name: &str, taken: impl Fn(&str) -> bool) -> String {
    let base = slug(name);
    if !taken(&base) {
        return base;
    }
    (2..=u32::MAX)
        .map(|n| format!("{base}-{n}"))
        .find(|id| !taken(id))
        .unwrap_or(base)
}

/// Reads one preset file. A file over the shared cap ([`rule::SET_MAX_BYTES`], [`rule::SET_MAX_RULES`]), that is not a
/// regular file or is not text is damaged, not dropped.
fn load(path: &Path, id: &str) -> Result<Preset, Problem> {
    let text = read_text(path).map_err(|e| Problem::Unreadable(e.to_string()))?;
    parse_file(&text, id)
}

/// Reads the text of a preset file, as [`load`] does once the file is read.
fn parse_file(text: &str, id: &str) -> Result<Preset, Problem> {
    check_text(text).map_err(|e| Problem::Unreadable(e.to_string()))?;
    let file: PresetFile = store::parse(text)?;
    let name = file.name.trim();
    if name.is_empty() || name.chars().any(char::is_control) {
        return Err(Problem::Unreadable("the name is not usable".to_owned()));
    }
    check_text(&file.rules).map_err(|e| Problem::Unreadable(e.to_string()))?;
    let mut rules = rule::Document::parse(&file.rules);
    if file.version >= 2 && !file.disabled.is_empty() {
        // the cap comes before any parsing of the disabled rules: the helper reads this file as root
        let enabled = rules
            .lines
            .iter()
            .filter(|l| !matches!(l, rule::Line::Blank(_) | rule::Line::Comment(_)))
            .count();
        if file.disabled.len().saturating_add(enabled) > rule::SET_MAX_RULES {
            return Err(Problem::Unreadable(ImportError::TooManyRules.to_string()));
        }
        let mut disabled = Vec::new();
        for (n, d) in file.disabled.iter().enumerate() {
            if d.rule.contains(['\n', '\r']) {
                return Err(Problem::Unreadable(format!(
                    "disabled rule {} is more than one line",
                    n + 1
                )));
            }
            let rule = rule::parse_rule(&d.rule).map_err(|e| {
                Problem::Unreadable(format!("disabled rule {} is not a rule: {e}", n + 1))
            })?;
            disabled.push((d.line, rule));
        }
        rules = rules.with_disabled(disabled);
        check_text(&rules.to_string()).map_err(|e| Problem::Unreadable(e.to_string()))?;
    }
    check_rule_count(&rules).map_err(|e| Problem::Unreadable(e.to_string()))?;
    Ok(Preset {
        id: id.to_owned(),
        name: name.to_owned(),
        rules,
    })
}

/// A file name from a name: its ASCII letters and digits in lower case, one hyphen between the
/// rest; `preset` when nothing is left.
fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    out.truncate(ID_LIMIT);
    let out = out.trim_end_matches('-');
    if out.is_empty() {
        "preset".to_owned()
    } else {
        out.to_owned()
    }
}

/// The rules as the text of a rule file, one per line.
#[must_use]
pub fn rules_text(rules: &[Rule]) -> String {
    let mut text = String::new();
    for rule in rules {
        text.push_str(&rule.to_string());
        text.push('\n');
    }
    text
}

/// The rules that allow the devices that are allowed now, as `generate-policy` writes them
/// ([`crate::policy`]), equal rules once, in handle order. A device that is blocked or rejected
/// gets none: the user has not approved it, and a preset must not quietly do it for them.
#[must_use]
pub fn rules_for_devices(devices: &[Device]) -> Vec<Rule> {
    let mut allowed: Vec<Device> = devices
        .iter()
        .filter(|d| d.target == DeviceTarget::Allow)
        .cloned()
        .collect();
    allowed.sort_by_key(|d| d.handle);
    generate_from(&allowed, Options::default())
        .into_iter()
        .map(|g| g.rule)
        .collect()
}

/// Lists the devices now connected through `daemon`, for [`Presets::create_from_devices`].
///
/// # Errors
/// What `list_devices` fails with.
pub async fn from_connected<D: Daemon>(daemon: &D) -> DaemonResult<Vec<Device>> {
    crate::daemon::readable(daemon.list_devices(&Rule::new(Target::Match)).await?)
}
