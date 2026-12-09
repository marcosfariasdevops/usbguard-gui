//! The presets as a list a frontend shows, and what Save would change: the order, the counts and
//! the reviews, worked out once for every frontend.

use super::{ApplyContext, ApplyOffer, Presets};
use crate::active::{ChangeList, Diff, Status};
use crate::store::Problem;
use crate::text::Message;
use crate::text::pages::{Fixed, Page, presets as ps};

/// One line of the list of presets: a preset by name, or a file that is not used. It says how the preset stands
/// in the window now, so a frontend shows the row and works nothing out about it.
#[derive(Clone, Debug, PartialEq, Eq)]
// why: each flag is a fact the row shows or not, and they are independent
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is a fact of its own that the row shows or leaves out"
)]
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
    /// It is the active preset.
    pub active: bool,
    /// It is the active preset and the live policy no longer equals it.
    pub modified: bool,
    /// It was imported and not applied since (#72).
    pub not_reviewed: bool,
    /// What Apply of it does now, and the reason to tell beside it.
    pub apply: ApplyOffer,
    /// It can be exported: it is a preset and every line of it is understood.
    pub can_export: bool,
    /// Its unsaved changes can be discarded: it has a draft and a saved copy to go back to.
    pub can_discard: bool,
}

impl ListRow {
    /// Whether this is a file that is not used.
    #[must_use]
    pub const fn damaged(&self) -> bool {
        self.damage.is_some()
    }

    /// Whether the row carries the warning icon: a file that is not used, or a preset not reviewed that
    /// has broad rules. The words beside it say which; it is never told by the icon alone.
    #[must_use]
    pub const fn warns(&self) -> bool {
        self.damaged() || (self.not_reviewed && self.broad_count > 0)
    }
}

/// What the Presets page waits for. It says one thing at a time: [`Busy::of`] picks it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Busy {
    /// The connected devices are being read for a preset made from them.
    ReadingDevices,
    /// A change waits for the Helper and its password prompt, or a review or an apply runs.
    Working,
    /// The saved presets are being read.
    ReadingSaved,
}

impl Busy {
    /// What the page says it waits for, the first of: the connected devices being read (`generating`), a change, a
    /// review or an apply under way (`working`), the saved presets being read (`loading`). `None` when it waits
    /// for nothing.
    #[must_use]
    pub const fn of(generating: bool, working: bool, loading: bool) -> Option<Self> {
        if generating {
            Some(Self::ReadingDevices)
        } else if working {
            Some(Self::Working)
        } else if loading {
            Some(Self::ReadingSaved)
        } else {
            None
        }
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

/// What a Save review shows: what Save does, then the rules it changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveLines {
    /// That the preset is kept as new, or that its saved copy changes as below.
    pub intro: Message,
    /// The lists of rules added, removed and moved that are not empty.
    pub changes: Vec<ChangeList>,
}

/// What the Save All review shows: what it does, then a line per preset.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveAllLines {
    pub intro: Message,
    pub presets: Vec<Message>,
}

impl SaveReview {
    /// What the Save review shows.
    #[must_use]
    pub fn lines(&self) -> SaveLines {
        SaveLines {
            intro: Message::Fixed(Fixed::Presets(if self.saved {
                ps::Fixed::SaveChanged
            } else {
                ps::Fixed::SaveNew
            })),
            changes: self.diff.lists(),
        }
    }

    /// This preset's line in the Save All review: what it changes in the saved copy, or its number of rules when it was
    /// never saved.
    #[must_use]
    pub fn summary(&self) -> Message {
        let count = |list: &Vec<String>| u64::try_from(list.len()).unwrap_or(u64::MAX);
        let diff = &self.diff;
        Message::Page(Page::Presets(if self.saved {
            ps::Page::SaveAllSaved {
                preset: self.name.clone(),
                added: count(&diff.added),
                removed: count(&diff.removed),
                moved: count(&diff.moved),
            }
        } else {
            ps::Page::SaveAllNew {
                preset: self.name.clone(),
                count: count(&diff.added),
            }
        }))
    }
}

impl Presets {
    /// The list: the presets by name, then the files that are not used, so none is hidden. `context` is what
    /// the rest of the window knows, which says which preset is the active one and what Apply of each does;
    /// `unreviewed` is the ids of the presets imported and not applied since.
    #[must_use]
    pub fn rows(&self, context: &ApplyContext<'_>, unreviewed: &[String]) -> Vec<ListRow> {
        let used = self.presets().iter().map(|p| {
            let active = !context.active_id.is_empty() && context.active_id == p.id();
            let (saved, unsaved) = (self.is_saved(p.id()), self.unsaved(p.id()));
            ListRow {
                id: p.id().to_owned(),
                name: p.name().to_owned(),
                rule_count: p.rule_count(),
                unreadable_lines: p.unparsed_count(),
                disabled_count: p.disabled_count(),
                broad_count: p.broad_rules().len(),
                damage: None,
                saved,
                unsaved,
                active,
                modified: active && context.active_status == Status::Modified,
                not_reviewed: unreviewed.iter().any(|id| id == p.id()),
                apply: self.apply_offer(p.id(), context),
                can_export: p.unparsed_count() == 0,
                can_discard: unsaved && saved,
            }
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
            active: false,
            modified: false,
            not_reviewed: false,
            apply: ApplyOffer::default(),
            can_export: false,
            can_discard: false,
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

    /// The place of the preset `id` in [`Presets::rows`]; a damaged file with that id is no preset.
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

    /// What the Save All review shows, a line for each preset that has a draft.
    #[must_use]
    pub fn save_all_lines(&self) -> SaveAllLines {
        let reviews = self.save_all_review();
        SaveAllLines {
            intro: Message::Page(Page::Presets(ps::Page::SaveAllIntro {
                count: u64::try_from(reviews.len()).unwrap_or(u64::MAX),
            })),
            presets: reviews.iter().map(SaveReview::summary).collect(),
        }
    }
}
