//! The presets as a frontend shows them (#329): the presets, the list's rows with how each stands in the window,
//! and what the Presets page and a preset's editor offer and say now. All of it is worked out here from what the
//! services keep, so a frontend shows a view and keeps nothing to derive any of it from.

use std::sync::Arc;

use usbguard_gui_core::active::Status;
use usbguard_gui_core::devices::{Row as DeviceRow, UsbIds};
use usbguard_gui_core::editor;
use usbguard_gui_core::presets::{ApplyFacts, Busy, ListRow, Preset, Presets};
use usbguard_gui_core::rule::BroadRule;
use usbguard_gui_core::rules_view::Row;

use super::StoreState;

/// What the session knows beside the presets that they are shown against.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PresetsStanding {
    /// The connection, the protection and the active preset, which decide what can be applied.
    pub facts: ApplyFacts,
    /// The active preset's name, empty when there is none.
    pub active_name: String,
    /// There is no active preset and no preset equals the live rules.
    pub live_unsaved: bool,
    /// The ids of the presets imported and not applied since (#72).
    pub unreviewed: Vec<String>,
    /// The broad rules of the preset the last action imported.
    pub imported_broad: Vec<BroadRule>,
}

/// The notice that the live policy no longer equals the active preset, with what it offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModifiedNotice {
    /// The active preset.
    pub id: String,
    pub name: String,
    /// Save into preset can be asked now. Whether Re-apply can is [`PresetsView::can_apply`].
    pub can_save_into: bool,
}

/// The presets as the frontend shows them: read-only, a new value after each change of the presets or of
/// what they are shown against.
#[derive(Clone, Debug)]
// why: each bool is a separate answer a frontend shows on its own, not states of one thing
#[expect(
    clippy::struct_excessive_bools,
    reason = "each bool is a separate answer a frontend shows on its own"
)]
pub struct PresetsView {
    pub presets: Arc<Presets>,
    /// Whether the saved presets can be used now; until they can nothing is saved or applied.
    pub store: StoreState,
    /// What the page says it waits for, one thing at a time ([`Busy::of`]): the connected devices being read, a
    /// change, a review or an apply under way, the saved presets being read. `None` when it waits for nothing.
    pub busy: Option<Busy>,
    /// The list: the presets by name, then the files that are not used, each with whether it is the active
    /// preset, Modified or Not reviewed, whether it warns, and what Apply of it does.
    pub rows: Vec<ListRow>,
    /// The daemon is reached, so the connected devices can be listed.
    pub connected: bool,
    /// An edit of a preset's rules reads the connected devices, for the lock-out guard.
    pub editing: bool,
    /// Rename can be asked now: no change waits for the Helper.
    pub can_rename: bool,
    /// Delete can be asked now: no change waits for the Helper.
    pub can_delete: bool,
    /// A preset can be made from the connected devices now.
    pub can_generate: bool,
    /// Save and Save All can be asked now: the saved presets are known and no change waits for the Helper.
    pub can_save: bool,
    /// The window lets a preset be applied now: connected, not Paused, and no review or apply running. What
    /// Apply of one preset does is its row's.
    pub can_apply: bool,
    /// There are presets and no store keeps them: the notice that they are not protected shows.
    pub unprotected: bool,
    /// The live policy no longer equals the active preset: the notice with Save into preset and Re-apply.
    pub modified: Option<ModifiedNotice>,
    /// The live rules are no preset's and there are presets: the notice that offers to save them as one.
    pub offer_save: bool,
    /// The broad rules of the preset just imported, until the next action.
    pub imported_broad: Vec<BroadRule>,
    /// The connected devices, which Add rule of a preset's editor offers a rule for.
    pub devices: Vec<DeviceRow>,
    ids: Arc<UsbIds>,
}

impl PartialEq for PresetsView {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.presets, &other.presets)
            && self.store == other.store
            && self.busy == other.busy
            && self.rows == other.rows
            && self.connected == other.connected
            && self.editing == other.editing
            && self.can_rename == other.can_rename
            && self.can_delete == other.can_delete
            && self.can_generate == other.can_generate
            && self.can_save == other.can_save
            && self.can_apply == other.can_apply
            && self.unprotected == other.unprotected
            && self.modified == other.modified
            && self.offer_save == other.offer_save
            && self.imported_broad == other.imported_broad
            && self.devices == other.devices
    }
}

/// What the library knows by itself of the presets a view shows.
pub(super) struct Shelf {
    pub store: StoreState,
    pub waiting: bool,
    pub generating: bool,
    /// An edit of a preset's rules is under way.
    pub editing: bool,
    /// The connected devices.
    pub devices: Vec<DeviceRow>,
    pub ids: Arc<UsbIds>,
}

/// One preset's rules, as the rule editor lists them.
#[derive(Clone, Debug, PartialEq, Eq)]
// why: each bool is a separate answer the editor shows on its own, not states of one thing
#[expect(
    clippy::struct_excessive_bools,
    reason = "each bool is a separate answer the editor shows on its own"
)]
pub struct PresetRules {
    pub name: String,
    /// In the order `USBGuard` decides in, each with whether it is disabled.
    pub rows: Vec<(Row, bool)>,
    /// The lines the parser does not understand, which are kept and not listed.
    pub unreadable: usize,
    /// It is the active preset and the live policy no longer equals it: the editor says so and offers Apply.
    pub modified: bool,
    /// Apply can be asked for from the editor now: the window lets a preset be applied and every line of
    /// this one is understood.
    pub can_apply: bool,
    /// An edit reads the connected devices: the editor says so.
    pub checking: bool,
    /// A rule can be added, changed, moved or deleted and the text saved now: no edit is under way.
    pub can_edit: bool,
}

impl PresetRules {
    /// What the preset allows of its editor now, which the editor's text, its rows and Add rule's form go by
    /// ([`editor::TextEditor::state`], [`editor::RuleOffer`], [`editor::AddForm::state`]).
    #[must_use]
    pub const fn allowed(&self) -> editor::Allowed {
        editor::Allowed {
            edit: self.can_edit,
            apply: self.can_apply,
            modified: self.modified,
        }
    }

    /// What the row of the rule at `at` offers now: Move up and down, Change to and the other edits.
    #[must_use]
    pub fn offer(&self, at: usize) -> editor::RuleOffer {
        let target = self.rows.get(at).and_then(|(row, _)| row.target);
        editor::RuleOffer::of(at, self.rows.len(), target, self.allowed())
    }
}

impl PresetsView {
    /// A view of `presets` with nothing waiting, nothing known of the rest of the window and the names of no
    /// USB ID database: what a frontend's test shows without a session.
    #[must_use]
    pub fn new(presets: Presets, store: StoreState) -> Self {
        Self::against(presets, store, &PresetsStanding::default())
    }

    /// As [`PresetsView::new`], shown against what the session would know (`standing`).
    #[must_use]
    pub fn against(presets: Presets, store: StoreState, standing: &PresetsStanding) -> Self {
        let shelf = Shelf {
            store,
            waiting: false,
            generating: false,
            editing: false,
            devices: Vec::new(),
            ids: Arc::new(UsbIds::default()),
        };
        let presets = Arc::new(presets);
        Self::build(Arc::clone(&presets), &presets, shelf, standing)
    }

    /// The view that hands out `shared` and says everything else of `presets`, which `shared` is a copy of.
    pub(super) fn build(
        shared: Arc<Presets>,
        presets: &Presets,
        shelf: Shelf,
        standing: &PresetsStanding,
    ) -> Self {
        let facts = &standing.facts;
        let store_known = shelf.store == StoreState::Known;
        let listed = !presets.presets().is_empty();
        let modified = (facts.active_status == Status::Modified).then(|| ModifiedNotice {
            id: facts.active_id.clone(),
            name: standing.active_name.clone(),
            can_save_into: !facts.busy,
        });
        Self {
            busy: Busy::of(
                shelf.generating,
                shelf.waiting || facts.busy,
                shelf.store == StoreState::Loading,
            ),
            rows: presets.rows(&facts.context(store_known), &standing.unreviewed),
            connected: facts.connected,
            editing: shelf.editing,
            can_rename: !shelf.waiting,
            can_delete: !shelf.waiting,
            can_generate: facts.connected && !shelf.generating,
            can_save: store_known && !shelf.waiting,
            can_apply: facts.open(),
            unprotected: listed && !presets.has_store(),
            modified,
            offer_save: listed && standing.live_unsaved,
            imported_broad: standing.imported_broad.clone(),
            presets: shared,
            store: shelf.store,
            devices: shelf.devices,
            ids: shelf.ids,
        }
    }

    /// The row of the preset or the unused file `id`.
    #[must_use]
    pub fn row(&self, id: &str) -> Option<&ListRow> {
        self.rows.iter().find(|row| row.id == id)
    }

    /// The rules of the preset `id`, or `None` when no preset has that id.
    #[must_use]
    pub fn rules(&self, id: &str) -> Option<PresetRules> {
        let preset = self.presets.get(id)?;
        let unreadable = preset.unparsed_count();
        let row = self.row(id);
        Some(PresetRules {
            name: preset.name().to_owned(),
            rows: editor::rows(preset.document(), &self.ids),
            unreadable,
            modified: row.is_some_and(|row| row.modified),
            can_apply: self.can_apply && unreadable == 0,
            checking: self.editing,
            can_edit: !self.editing,
        })
    }

    /// The preset `id` as rule text, empty when no preset has that id.
    #[must_use]
    pub fn text_of(&self, id: &str) -> String {
        self.presets.get(id).map_or_default(Preset::text)
    }
}

#[cfg(test)]
#[path = "view_tests.rs"]
mod tests;
