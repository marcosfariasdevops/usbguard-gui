//! The user's corrections to the port map (issue #19): firmware location data is often missing
//! or wrong, and the user knows where their ports are.
//!
//! A [`Correction`] moves a port to a side, puts it at a place along that side, names it or hides
//! it (an internal port such as the webcam's). Corrections are keyed by [`PortId`], which stays the
//! same when the buses are numbered differently, so they survive restarts; a port the computer
//! no longer has keeps its correction for when it comes back.
//!
//! They are kept per user in `ports.toml` in the app's config directory
//! ([ADR 0016](../../../../docs/adr/0016-port-corrections.md)) as named [`Layout`]s, one of them
//! active: a laptop alone and a laptop on a dock have different ports (#20).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::{Outline, PortId, Side};
use crate::devices::text::{LIMIT, sanitize};
use crate::store::Document;

/// What the user changed about one port. The default changes nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Correction {
    /// The side it is drawn on, instead of the firmware's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub side: Option<Side>,
    /// Its place along its side, from 0; ports without one follow, in the firmware's order.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order: Option<u32>,
    /// The user's name for it, such as "left USB-C"; empty for none.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// Left off the outline and the Ports group; still in the tree.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
}

/// A named set of corrections.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Layout {
    /// Empty for the layout the app makes on the first correction.
    pub name: String,
    /// By [`PortId::as_str`].
    pub ports: BTreeMap<String, Correction>,
}

impl Layout {
    /// The correction for `id`, if it has one.
    #[must_use]
    pub fn get(&self, id: &PortId) -> Option<&Correction> {
        self.ports.get(id.as_str())
    }

    /// Changes the correction for `id`; one that ends up changing nothing is dropped.
    pub fn correct(&mut self, id: &PortId, change: impl FnOnce(&mut Correction)) {
        let mut correction = self.ports.remove(id.as_str()).unwrap_or_default();
        change(&mut correction);
        correction.name = sanitize(&correction.name, LIMIT);
        if correction != Correction::default() {
            self.ports.insert(id.as_str().to_owned(), correction);
        }
    }
}

/// `ports.toml`: the layouts and which one is active.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Layouts {
    pub version: i64,
    /// An index into `layouts`.
    pub active: usize,
    pub layouts: Vec<Layout>,
}

impl Default for Layouts {
    fn default() -> Self {
        Self {
            version: Self::VERSION,
            active: 0,
            layouts: Vec::new(),
        }
    }
}

impl Document for Layouts {
    const VERSION: i64 = 1;
}

impl Layouts {
    /// The active layout; `None` until the first correction.
    #[must_use]
    pub fn current(&self) -> Option<&Layout> {
        self.layouts.get(self.active)
    }

    /// The active layout, made when there is none.
    pub fn current_mut(&mut self) -> &mut Layout {
        if self.active >= self.layouts.len() {
            self.layouts.push(Layout::default());
            self.active = self.layouts.len() - 1;
        }
        &mut self.layouts[self.active]
    }

    /// The layouts' names, in order; the one made by the first correction has none.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.layouts.iter().map(|l| l.name.as_str())
    }

    /// `name` made safe, or with a number after it when a layout already has it: "Dock 2".
    fn free_name(&self, name: &str) -> String {
        let base = sanitize(name, LIMIT);
        let taken = |candidate: &str| self.names().any(|n| n == candidate);
        if !taken(&base) {
            return base;
        }
        // one more number than there are layouts is always free
        (2..=self.layouts.len() + 1)
            .map(|n| format!("{base} {n}"))
            .find(|candidate| !taken(candidate))
            .unwrap_or(base)
    }

    /// Adds a layout named `name`, a copy of the active one when `copy` (else with no
    /// corrections), and makes it active. Returns its index.
    pub fn add(&mut self, name: &str, copy: bool) -> usize {
        let ports = if copy {
            self.current().map_or_default(|l| l.ports.clone())
        } else {
            BTreeMap::new()
        };
        let name = self.free_name(name);
        self.layouts.push(Layout { name, ports });
        self.active = self.layouts.len() - 1;
        self.active
    }

    /// Renames the layout at `index`; an empty name changes nothing. `false` when there is none.
    pub fn rename(&mut self, index: usize, name: &str) -> bool {
        if index >= self.layouts.len() {
            return false;
        }
        if sanitize(name, LIMIT).is_empty() {
            return true;
        }
        // its own name is free for it
        self.layouts[index].name.clear();
        self.layouts[index].name = self.free_name(name);
        true
    }

    /// Removes the layout at `index`; the active one stays active, or the one before takes its
    /// place. With none left the firmware's outline shows.
    pub fn remove(&mut self, index: usize) -> bool {
        if index >= self.layouts.len() {
            return false;
        }
        self.layouts.remove(index);
        if self.active > index || (self.active == index && self.active > 0) {
            self.active -= 1;
        }
        true
    }

    /// Makes the layout at `index` active; `false` when there is none.
    pub fn switch(&mut self, index: usize) -> bool {
        if index >= self.layouts.len() {
            return false;
        }
        self.active = index;
        true
    }

    /// The index of the active layout, `None` while there is none.
    #[must_use]
    pub fn active_index(&self) -> Option<usize> {
        (self.active < self.layouts.len()).then_some(self.active)
    }

    /// Whether there is a layout to switch from, duplicate, rename or delete: none until the first correction or
    /// the first layout made.
    #[must_use]
    pub fn has_layout(&self) -> bool {
        self.active_index().is_some()
    }

    /// Back to what the firmware says for one port.
    pub fn reset(&mut self, id: &PortId) {
        if let Some(layout) = self.layouts.get_mut(self.active) {
            layout.ports.remove(id.as_str());
        }
    }

    /// Back to what the firmware says for every port of the active layout.
    pub fn reset_all(&mut self) {
        if let Some(layout) = self.layouts.get_mut(self.active) {
            layout.ports.clear();
        }
    }

    /// Moves the port `id` `step` places along its side of `outline` (negative: towards the start),
    /// writing every port of that side's place so the order holds; `false` when it is on no side or
    /// already at that end.
    pub fn move_along(&mut self, outline: &Outline, id: &PortId, step: i32) -> bool {
        let Some((_, ports)) = outline
            .sides
            .iter()
            .find(|(_, ports)| ports.iter().any(|e| &e.port.id == id))
        else {
            return false;
        };
        let mut ids: Vec<&PortId> = ports.iter().map(|e| &e.port.id).collect();
        let Some(at) = ids.iter().position(|p| *p == id) else {
            return false;
        };
        let last = ids.len() - 1;
        let to = if step < 0 {
            at.saturating_sub(step.unsigned_abs() as usize)
        } else {
            at.saturating_add(step.unsigned_abs() as usize).min(last)
        };
        if to == at {
            return false;
        }
        let moved = ids.remove(at);
        ids.insert(to, moved);
        let layout = self.current_mut();
        for (place, id) in (0..).zip(ids) {
            layout.correct(id, |c| c.order = Some(place));
        }
        true
    }
}
