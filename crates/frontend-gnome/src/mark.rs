//! What marks a device, a rule or an entry of the activity: core's `Mark` says which, this says the icon and the
//! style GNOME draws it with. The words next to a mark always say the same.

use usbguard_gui_core::mark::Mark;

/// The symbolic icon of a mark, which the words next to it go with: the state is never told by the icon alone.
pub const fn mark_icon(mark: Mark) -> &'static str {
    match mark {
        Mark::Allowed => "object-select-symbolic",
        Mark::Blocked => "system-lock-screen-symbolic",
        Mark::Rejected => "dialog-error-symbolic",
        Mark::Matches => "edit-find-symbolic",
        Mark::Unreadable => "dialog-warning-symbolic",
        Mark::Unknown => "dialog-question-symbolic",
    }
}

/// The style of a mark's icon: green for allowed and red for rejected, none for the others.
pub const fn state_style(mark: Mark) -> Option<&'static str> {
    match mark {
        Mark::Allowed => Some("success"),
        Mark::Rejected => Some("error"),
        Mark::Blocked | Mark::Matches | Mark::Unreadable | Mark::Unknown => None,
    }
}
