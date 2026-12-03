//! Whether a preset on the list can be applied now, and if it cannot (or comes with a catch), why.
//! The Presets page offers Apply from this and shows the reason beside the button.

use super::{Error, NameProblem, Presets};
use crate::active::Status;
use crate::protection::Protection;

/// What the rest of the window knows that decides whether anything can be applied.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ApplyContext<'a> {
    /// The daemon is connected.
    pub connected: bool,
    /// The protection, `None` while it is not known. While it is Paused the rules' outcome is judged
    /// against what Paused allows, so applying waits until it ends.
    pub protection: Option<Protection>,
    /// The active preset is being read, applied or settled.
    pub busy: bool,
    /// The saved presets are known: until they are, nothing is saved or applied.
    pub store_known: bool,
    /// The id of the active preset, empty for none.
    pub active_id: &'a str,
    /// How the live policy stands against the active preset.
    pub active_status: Status,
}

/// What the window last said of the connection and the active preset, as a frontend hands it over in
/// words and keys; with the library's own state it makes an [`ApplyContext`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApplyFacts {
    pub connected: bool,
    pub protection: Option<Protection>,
    pub busy: bool,
    pub active_id: String,
    pub active_status: Status,
}

impl Default for ApplyFacts {
    fn default() -> Self {
        Self {
            connected: false,
            protection: None,
            busy: false,
            active_id: String::new(),
            active_status: Status::Unknown,
        }
    }
}

impl ApplyFacts {
    /// The facts from a frontend's keys: `protection` and `active_status` as their `key`s name them (any
    /// other is not known).
    #[must_use]
    pub fn from_keys(
        connected: bool,
        protection: &str,
        busy: bool,
        active_id: &str,
        active_status: &str,
    ) -> Self {
        Self {
            connected,
            protection: Protection::from_key(protection),
            busy,
            active_id: active_id.to_owned(),
            active_status: Status::from_key(active_status).unwrap_or(Status::Unknown),
        }
    }

    /// Whether any preset can be applied now, see [`ApplyContext::open`].
    #[must_use]
    pub fn open(&self) -> bool {
        ApplyContext::open(self.connected, self.protection, self.busy)
    }

    /// What the page offers for the preset `id` of `presets`; `store_known` is whether the saved presets
    /// have been read.
    #[must_use]
    pub fn offer(&self, presets: &Presets, id: &str, store_known: bool) -> ApplyOffer {
        presets.apply_offer(
            id,
            &ApplyContext {
                connected: self.connected,
                protection: self.protection,
                busy: self.busy,
                store_known,
                active_id: &self.active_id,
                active_status: self.active_status,
            },
        )
    }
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
    pub fn open(connected: bool, protection: Option<Protection>, busy: bool) -> bool {
        connected && protection != Some(Protection::Paused) && !busy
    }

    fn paused(&self) -> bool {
        self.protection == Some(Protection::Paused)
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
        let in_effect = context.active_id == id && context.active_status == Status::Active;
        let enabled = ApplyContext::open(context.connected, context.protection, context.busy)
            && context.store_known
            && !unreadable
            && !unsaved_for_good
            && !in_effect;
        let hint = if context.paused() {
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
