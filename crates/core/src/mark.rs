//! How a device, a rule or an event is marked on screen next to its words, whatever the toolkit draws the mark with:
//! one decision for every frontend, which keeps only the icon of each mark. The words always say the same; the mark
//! is never the only way a state is told.

use crate::activity::Event;
use crate::daemon::DeviceTarget;
use crate::rule::Target;

/// What a device, a rule or an event is marked as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    /// Let in: a device that is allowed, a rule that allows.
    Allowed,
    /// Kept out: a device that is blocked, a rule that blocks.
    Blocked,
    /// Turned away: a device that is rejected, a rule that rejects.
    Rejected,
    /// A rule that only matches or names a device, and decides nothing itself.
    Matches,
    /// A rule this app cannot read.
    Unreadable,
    /// What the daemon does with a device is not known: it does not list it.
    Unknown,
}

impl Mark {
    /// A device the daemon lists, by what it does with it.
    #[must_use]
    pub const fn of_device(state: DeviceTarget) -> Self {
        match state {
            DeviceTarget::Allow => Self::Allowed,
            DeviceTarget::Block => Self::Blocked,
            DeviceTarget::Reject => Self::Rejected,
        }
    }

    /// A device in a port, where a rejected one is as kept out as a blocked one; `None` for one the daemon does not
    /// list.
    #[must_use]
    pub const fn of_plugged(state: Option<DeviceTarget>) -> Self {
        match state {
            Some(DeviceTarget::Allow) => Self::Allowed,
            Some(DeviceTarget::Block | DeviceTarget::Reject) => Self::Blocked,
            None => Self::Unknown,
        }
    }

    /// A rule, by what it does; `None` for one that could not be read.
    #[must_use]
    pub const fn of_target(target: Option<Target>) -> Self {
        match target {
            Some(Target::Allow) => Self::Allowed,
            Some(Target::Block) => Self::Blocked,
            Some(Target::Reject) => Self::Rejected,
            Some(Target::Match | Target::Device) => Self::Matches,
            None => Self::Unreadable,
        }
    }

    /// An entry of the activity, by what happened to its device.
    #[must_use]
    pub const fn of_event(event: Event) -> Self {
        match event {
            Event::PluggedAllowed | Event::Allow | Event::AllowAlways => Self::Allowed,
            Event::PluggedBlocked | Event::Block => Self::Blocked,
            Event::PluggedRejected => Self::Rejected,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_device_a_rule_and_an_event_that_do_the_same_are_marked_the_same() {
        assert_eq!(Mark::of_device(DeviceTarget::Allow), Mark::Allowed);
        assert_eq!(Mark::of_device(DeviceTarget::Block), Mark::Blocked);
        assert_eq!(Mark::of_device(DeviceTarget::Reject), Mark::Rejected);
        assert_eq!(Mark::of_target(Some(Target::Allow)), Mark::Allowed);
        assert_eq!(Mark::of_target(Some(Target::Block)), Mark::Blocked);
        assert_eq!(Mark::of_target(Some(Target::Reject)), Mark::Rejected);
        for event in [Event::PluggedAllowed, Event::Allow, Event::AllowAlways] {
            assert_eq!(Mark::of_event(event), Mark::Allowed);
        }
        for event in [Event::PluggedBlocked, Event::Block] {
            assert_eq!(Mark::of_event(event), Mark::Blocked);
        }
        assert_eq!(Mark::of_event(Event::PluggedRejected), Mark::Rejected);
    }

    #[test]
    fn a_rule_that_only_matches_or_cannot_be_read_has_a_mark_of_its_own() {
        assert_eq!(Mark::of_target(Some(Target::Match)), Mark::Matches);
        assert_eq!(Mark::of_target(Some(Target::Device)), Mark::Matches);
        assert_eq!(Mark::of_target(None), Mark::Unreadable);
    }

    #[test]
    fn a_rejected_device_in_a_port_is_marked_as_kept_out_and_an_unlisted_one_as_unknown() {
        assert_eq!(Mark::of_plugged(Some(DeviceTarget::Reject)), Mark::Blocked);
        assert_eq!(Mark::of_plugged(Some(DeviceTarget::Allow)), Mark::Allowed);
        assert_eq!(Mark::of_plugged(None), Mark::Unknown);
    }
}
