//! The devices of the first run as the user's choice: each candidate with whether it is ticked.
//! A frontend shows the list and tells which one the user toggled; what may be toggled, and what
//! the choice then is, is decided here, the same for every frontend.

use super::Candidate;
use crate::daemon::DeviceHandle;

/// The candidates to choose from and which of them are chosen.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Selection {
    entries: Vec<(Candidate, bool)>,
}

impl Selection {
    /// The candidates as they start, each with whether it is chosen at first.
    #[must_use]
    pub fn new(entries: Vec<(Candidate, bool)>) -> Self {
        Self { entries }
    }

    /// The candidates in the order they are listed, each with whether it is chosen.
    #[must_use]
    pub fn entries(&self) -> &[(Candidate, bool)] {
        &self.entries
    }

    /// The handles of the chosen devices, in list order.
    #[must_use]
    pub fn chosen(&self) -> Vec<DeviceHandle> {
        self.entries
            .iter()
            .filter(|(_, chosen)| *chosen)
            .map(|(candidate, _)| candidate.row.handle)
            .collect()
    }

    /// Ticks or unticks the candidate at `at`. Answers the choice that results, or `None` when
    /// nothing changed: there is no such candidate, it is required (a root hub is always chosen) or
    /// it already is as asked.
    pub fn set_chosen(&mut self, at: usize, chosen: bool) -> Option<Vec<DeviceHandle>> {
        let (candidate, current) = self.entries.get_mut(at)?;
        if candidate.required || *current == chosen {
            return None;
        }
        *current = chosen;
        Some(self.chosen())
    }
}
