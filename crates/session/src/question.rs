//! The questions the session asks before a change (#365): before one that may leave no keyboard or mouse, and Apply's
//! review. Each reaches the frontend finished ([`Event::Asked`] with core's [`Question`]: its title, its text, the word
//! of the button that makes the change and whether that change is risky). The session holds the change that waits for
//! the answer; the frontend only answers confirm or cancel ([`crate::Session::answer`]), and the session withdraws the
//! question when it no longer applies ([`Event::Withdrawn`]): the device or the rule is gone, the daemon is lost, the
//! page the change was asked from has left.
//!
//! [`Event::Asked`]: crate::Event::Asked
//! [`Event::Withdrawn`]: crate::Event::Withdrawn
//! [`Question`]: usbguard_gui_core::text::Question

/// What a question waits on: one of each at a time, so a new question of a kind takes the place of the one before.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Asking {
    /// A Block of a device (`Session::act`), from its row, a notification or the status icon's menu.
    Block,
    /// A rule deleted from the policy on the Rules page (`Session::remove_rule`).
    Delete,
    /// Locked (`Session::protect`).
    Lock,
    /// A way out of an interrupted change (`Session::settle_interrupted`).
    Settle,
    /// Applying a preset, asked after its review (`Session::review_preset`).
    Apply,
    /// An edit of a preset's rules (`Session::edit_preset`).
    Edit,
    /// A port's rule template (`Session::write_port_template`).
    Template,
}

impl Asking {
    /// Whether the services thread holds what the question waits on, rather than the session thread.
    pub(crate) const fn on_services(self) -> bool {
        matches!(
            self,
            Self::Settle | Self::Apply | Self::Edit | Self::Template
        )
    }
}
