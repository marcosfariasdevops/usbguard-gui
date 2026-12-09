//! What the Rules page shows in place of the list when there is none to show.

/// Why the Rules page has no list to show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// The daemon is not reached.
    NotConnected,
    /// Reached, and the first listing has not arrived.
    Loading,
    /// Listed, and the policy has no rules.
    Empty,
}

impl Status {
    /// What shows in place of the list, or `None` when the list shows. `loaded`: a listing arrived since the
    /// daemon was reached; `failed`: the last listing failed, which the page says over the rows it has; `rules`: how
    /// many rules the list has.
    #[must_use]
    pub const fn of(connected: bool, loaded: bool, failed: bool, rules: usize) -> Option<Self> {
        if !connected {
            Some(Self::NotConnected)
        } else if !loaded && !failed {
            Some(Self::Loading)
        } else if loaded && rules == 0 {
            Some(Self::Empty)
        } else {
            None
        }
    }
}
