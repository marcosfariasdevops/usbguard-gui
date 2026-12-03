//! The presets as a list a frontend shows, and what Save would change: the order, the counts and
//! the reviews, worked out once for every frontend.

use super::Presets;
use crate::active::Diff;
use crate::store::Problem;

/// One line of the list of presets: a preset by name, or a file that is not used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListRow {
    pub id: String,
    /// The preset's name; for a damaged file, its path.
    pub name: String,
    pub rule_count: usize,
    /// Lines the parser does not understand, kept as written.
    pub unreadable_lines: usize,
    pub disabled_count: usize,
    pub broad_count: usize,
    /// Why the file is not used, for a damaged one.
    pub damage: Option<Problem>,
    /// The store (ADR 0020) holds it.
    pub saved: bool,
    /// It has a draft: changes not saved yet.
    pub unsaved: bool,
}

impl ListRow {
    /// Whether this is a file that is not used.
    #[must_use]
    pub const fn damaged(&self) -> bool {
        self.damage.is_some()
    }
}

/// What Save would change in a preset's saved copy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveReview {
    pub name: String,
    /// The store holds a copy; else the preset was never saved and every rule is added.
    pub saved: bool,
    pub diff: Diff,
}

impl Presets {
    /// The list: the presets by name, then the files that are not used, so none is hidden.
    #[must_use]
    pub fn list(&self) -> Vec<ListRow> {
        let used = self.presets().iter().map(|p| ListRow {
            id: p.id().to_owned(),
            name: p.name().to_owned(),
            rule_count: p.rule_count(),
            unreadable_lines: p.unparsed_count(),
            disabled_count: p.disabled_count(),
            broad_count: p.broad_rules().len(),
            damage: None,
            saved: self.is_saved(p.id()),
            unsaved: self.unsaved(p.id()),
        });
        let damaged = self.damaged().iter().map(|d| ListRow {
            id: d.id.clone(),
            name: d.path.display().to_string(),
            rule_count: 0,
            unreadable_lines: 0,
            disabled_count: 0,
            broad_count: 0,
            damage: Some(d.problem.clone()),
            saved: d.saved,
            unsaved: false,
        });
        used.chain(damaged).collect()
    }

    /// How many presets have a draft.
    #[must_use]
    pub fn unsaved_count(&self) -> usize {
        self.presets()
            .iter()
            .filter(|p| self.unsaved(p.id()))
            .count()
    }

    /// The place of the preset `id` in [`Presets::list`]; a damaged file with that id is no preset.
    #[must_use]
    pub fn row_of(&self, id: &str) -> Option<usize> {
        self.presets().iter().position(|p| p.id() == id)
    }

    /// What Save changes in the preset `id`; `None` when it has no draft.
    #[must_use]
    pub fn save_review(&self, id: &str) -> Option<SaveReview> {
        let diff = self.save_diff(id)?;
        Some(SaveReview {
            name: self.get(id)?.name().to_owned(),
            saved: self.is_saved(id),
            diff,
        })
    }

    /// What Save All changes: a review for each preset that has a draft, in list order.
    #[must_use]
    pub fn save_all_review(&self) -> Vec<SaveReview> {
        self.presets()
            .iter()
            .filter_map(|p| self.save_review(p.id()))
            .collect()
    }
}
