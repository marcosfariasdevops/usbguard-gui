//! Whether a preset on the list can be applied now, and if it cannot (or comes with a catch), why.
//! The Presets page offers Apply from this and shows the reason beside the button.

use super::{Error, NameProblem, Presets};

/// What the rest of the window knows that decides whether anything can be applied.
// why: each bool is one fact the window reports, and the offer is decided from all of them
#[expect(
    clippy::struct_excessive_bools,
    reason = "each bool is one fact the window reports, and the offer is decided from all of them"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ApplyContext<'a> {
    /// The daemon is connected.
    pub connected: bool,
    /// The protection is Paused: the rules' outcome is judged against what Paused allows, so
    /// applying waits until it ends.
    pub paused: bool,
    /// The active preset is being read, applied or settled.
    pub busy: bool,
    /// The saved presets are known: until they are, nothing is saved or applied.
    pub store_known: bool,
    /// The id of the active preset, empty for none.
    pub active_id: &'a str,
    /// The live rules are the active preset's, as applied.
    pub active_applied: bool,
}

/// Why Apply is off or comes with a catch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApplyHint {
    /// Paused is on: end it first.
    EndPausedFirst,
    /// The preset has lines the parser does not understand.
    NotUnderstood,
    /// The saved presets could not be read yet.
    StoreNotRead,
    /// With a store only the saved copy is applied, and this preset was never saved.
    SaveFirst,
    /// It has changes not saved: what is applied is the saved copy.
    AppliesSaved,
}

/// Apply for one preset: whether the button works, and the one reason to tell, if any.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ApplyOffer {
    pub enabled: bool,
    pub hint: Option<ApplyHint>,
}

impl ApplyContext<'_> {
    /// Whether the window lets a preset be applied at all now: connected, not Paused and not busy.
    #[must_use]
    pub const fn open(&self) -> bool {
        self.connected && !self.paused && !self.busy
    }
}

impl Presets {
    /// What the page offers for the preset `id`. A preset that is not listed offers nothing.
    #[must_use]
    pub fn apply_offer(&self, id: &str, context: &ApplyContext<'_>) -> ApplyOffer {
        let Some(preset) = self.get(id) else {
            return ApplyOffer {
                enabled: false,
                hint: None,
            };
        };
        let unreadable = preset.unparsed_count() > 0;
        // with the store only the saved copy is applied: a draft never saved cannot be
        let unsaved_for_good = self.has_store() && !self.is_saved(id);
        let in_effect = context.active_id == id && context.active_applied;
        let enabled =
            context.open() && context.store_known && !unreadable && !unsaved_for_good && !in_effect;
        let hint = if context.paused {
            Some(ApplyHint::EndPausedFirst)
        } else if unreadable {
            Some(ApplyHint::NotUnderstood)
        } else if !context.store_known {
            Some(ApplyHint::StoreNotRead)
        } else if unsaved_for_good {
            Some(ApplyHint::SaveFirst)
        } else if self.unsaved(id) {
            Some(ApplyHint::AppliesSaved)
        } else {
            None
        };
        ApplyOffer { enabled, hint }
    }
}

impl Error {
    /// Whether an answer with this key is a warning (the user can put it right: a name, a preset that
    /// went away) and not an error of the system.
    #[must_use]
    pub fn key_warns(key: &str) -> bool {
        [
            Self::NotFound,
            Self::Name(NameProblem::Empty),
            Self::Name(NameProblem::Invalid),
            Self::Name(NameProblem::Taken),
        ]
        .iter()
        .any(|error| error.key() == key)
    }
}
