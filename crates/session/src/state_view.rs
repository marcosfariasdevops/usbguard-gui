//! What a frontend shows of the protection state ([`ProtectionView`]): its headline (the state's name, what it
//! means and an icon), which choices its menu offers and which is checked, and the banner while it is not Protected.
//! A frontend shows these and decides nothing about them.

use usbguard_gui_core::protection::{Protection, Wanted};
use usbguard_gui_core::text::Message;
use usbguard_gui_core::text::pages::{Page, app};

use crate::ProtectionView;
use crate::banner::{Banner, Tone, fixed};

/// Where the computer stands, as its headline and the status icon name it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Standing {
    Protection(Protection),
    /// A change of state failed, or the Helper could not end Paused: an error, never Protected.
    Failed,
    /// Not connected, or the state is not known yet.
    NotConnected,
}

impl Standing {
    pub(crate) const fn icon(self) -> StateIcon {
        match self {
            Self::Protection(Protection::Protected) => StateIcon::Protected,
            Self::Protection(Protection::Locked) => StateIcon::Locked,
            Self::Protection(Protection::Paused) => StateIcon::Paused,
            Self::Protection(Protection::Custom) => StateIcon::Custom,
            Self::Failed => StateIcon::Failed,
            Self::NotConnected => StateIcon::NotConnected,
        }
    }

    /// The state's name; `left` is how long Paused has left, short, or empty.
    pub(crate) fn name(self, left: &str) -> Message {
        match self {
            Self::Protection(protection) => Message::ProtectionName {
                protection,
                left: left.to_owned(),
            },
            Self::Failed => Message::ProtectionFailed,
            Self::NotConnected => Message::ProtectionNotConnected,
        }
    }

    /// What the state means, for the tooltip.
    pub(crate) fn hint(self, left: &str) -> Message {
        match self {
            Self::Protection(protection) => Message::ProtectionHint {
                protection,
                left: left.to_owned(),
            },
            Self::Failed => Message::ProtectionEndFailedHint,
            Self::NotConnected => Message::ProtectionNotConnectedHint,
        }
    }
}

/// The icon that goes with a state's name, which a frontend maps to a name of its icon theme. The state is never
/// told by the icon alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StateIcon {
    Protected,
    Locked,
    Paused,
    Custom,
    Failed,
    NotConnected,
}

/// The protection state in a line: its name, what it means, and its icon.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Headline {
    pub name: Message,
    /// What the state means, for a tooltip.
    pub hint: Message,
    pub icon: StateIcon,
}

/// One state the user can ask for, as the menu offers it now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub wanted: Wanted,
    /// It can be chosen now.
    pub enabled: bool,
    /// It is the state now.
    pub checked: bool,
    /// Why it cannot be chosen, when there is a reason to give.
    pub hint: Option<Message>,
}

/// The state a choice leads to.
const fn reached(wanted: Wanted) -> Protection {
    match wanted {
        Wanted::Protected => Protection::Protected,
        Wanted::Locked => Protection::Locked,
        Wanted::Paused => Protection::Paused,
    }
}

impl ProtectionView {
    /// How long Paused has left, in the frontend's words (`say` is its adapter), or empty.
    fn left_said(&self, say: impl Fn(&Message) -> String) -> String {
        self.left().map_or_else(String::new, |left| say(&left))
    }

    pub(crate) const fn standing(&self) -> Standing {
        match self.shown {
            None => Standing::NotConnected,
            // why: the Helper could not end Paused and tries again: an error, never shown as Protected
            Some(_) if self.end_failed => Standing::Failed,
            Some(protection) => Standing::Protection(protection),
        }
    }

    /// The state's name, what it means and its icon. `say` is the frontend's adapter, which writes the time
    /// Paused has left.
    #[must_use]
    pub fn headline(&self, say: impl Fn(&Message) -> String) -> Headline {
        let standing = self.standing();
        let time = self.time_left().map_or_else(String::new, |time| say(&time));
        let left = self.left_said(say);
        Headline {
            name: standing.name(&time),
            hint: standing.hint(&left),
            icon: standing.icon(),
        }
    }

    /// Protected, Locked and Paused, in the menu's order: whether each can be chosen now and which is the state.
    #[must_use]
    pub fn choices(&self) -> [Choice; 3] {
        [Wanted::Protected, Wanted::Locked, Wanted::Paused].map(|wanted| {
            let connected = self.shown.is_some();
            let enabled = connected
                && match wanted {
                    // Protected means the baseline: with one that allows unknown devices it changes nothing
                    Wanted::Protected => self.baseline_guarded,
                    Wanted::Locked => true,
                    // the Helper starts and ends Paused; it is offered only when it can keep the deadline (ADR 0025)
                    Wanted::Paused => {
                        self.can_pause
                            && !matches!(self.shown, Some(Protection::Paused | Protection::Custom))
                    }
                };
            let unreachable = connected && wanted == Wanted::Protected && !self.baseline_guarded;
            Choice {
                wanted,
                enabled,
                checked: self.shown == Some(reached(wanted)),
                hint: unreachable.then(|| fixed(app::Fixed::NoProtected)),
            }
        })
    }

    /// The banner while the state is not Protected: what the state means, and whether it offers Back to Protected.
    /// `say` is the frontend's adapter, which writes the time Paused has left.
    #[must_use]
    pub fn banner(&self, say: impl Fn(&Message) -> String) -> Option<Banner> {
        let (words, tone) = match self.standing() {
            Standing::NotConnected | Standing::Protection(Protection::Protected) => return None,
            Standing::Failed => (Message::ProtectionEndFailedHint, Tone::Error),
            Standing::Protection(Protection::Locked) => {
                (fixed(app::Fixed::LockedBanner), Tone::Information)
            }
            Standing::Protection(Protection::Paused) => (
                Message::Page(Page::App(app::Page::PausedBanner {
                    left: self.left_said(say),
                    helper: self.helper,
                })),
                Tone::Warning,
            ),
            // why Protected is not offered goes after what Custom means: a GIO menu has no tooltip for it
            Standing::Protection(Protection::Custom) if !self.baseline_guarded => (
                Message::Page(Page::App(app::Page::Sentences {
                    parts: vec![
                        fixed(app::Fixed::CustomBanner),
                        fixed(app::Fixed::CustomNoProtected),
                    ],
                })),
                Tone::Warning,
            ),
            Standing::Protection(Protection::Custom) => {
                (fixed(app::Fixed::CustomBanner), Tone::Warning)
            }
        };
        Some(Banner {
            words,
            tone,
            // Custom has no Protected to go back to from here: its banner only says what it is
            action: self.shown != Some(Protection::Custom),
        })
    }
}

#[cfg(test)]
mod tests {
    use usbguard_gui_core::protection::Protection;
    use usbguard_gui_core::text::Message;
    use usbguard_gui_core::text::pages::{Page, app};

    use super::StateIcon;
    use crate::ProtectionView;
    use crate::banner::{Tone, fixed};

    fn view(shown: Protection) -> ProtectionView {
        ProtectionView {
            shown: Some(shown),
            helper: true,
            baseline_guarded: true,
            can_pause: true,
            ..ProtectionView::default()
        }
    }

    fn say(_: &Message) -> String {
        "5 minutes left".to_owned()
    }

    /// Whether each of Protected, Locked and Paused can be chosen and is checked.
    fn offered(view: &ProtectionView) -> [(bool, bool); 3] {
        view.choices()
            .map(|choice| (choice.enabled, choice.checked))
    }

    #[test]
    fn not_connected_offers_nothing_and_says_so() {
        let view = ProtectionView::default();
        assert_eq!(offered(&view), [(false, false); 3]);
        assert!(view.choices().iter().all(|choice| choice.hint.is_none()));
        let headline = view.headline(say);
        assert_eq!(headline.name, Message::ProtectionNotConnected);
        assert_eq!(headline.hint, Message::ProtectionNotConnectedHint);
        assert_eq!(headline.icon, StateIcon::NotConnected);
        assert_eq!(view.banner(say), None);
    }

    #[test]
    fn each_state_checks_its_own_choice() {
        assert_eq!(
            offered(&view(Protection::Protected)),
            [(true, true), (true, false), (true, false)]
        );
        assert_eq!(
            offered(&view(Protection::Locked)),
            [(true, false), (true, true), (true, false)]
        );
        assert_eq!(
            offered(&view(Protection::Paused)),
            [(true, false), (true, false), (false, true)],
            "Paused is not offered again while it is on"
        );
        assert_eq!(
            offered(&view(Protection::Custom)),
            [(true, false), (true, false), (false, false)],
            "Custom offers no Paused"
        );
    }

    #[test]
    fn paused_needs_a_helper_that_keeps_the_deadline() {
        let mut protected = view(Protection::Protected);
        protected.can_pause = false;
        assert_eq!(
            offered(&protected),
            [(true, true), (true, false), (false, false)]
        );
    }

    #[test]
    fn protected_needs_a_baseline_that_blocks_unknown_devices_and_says_why_not() {
        let mut custom = view(Protection::Custom);
        custom.baseline_guarded = false;
        let [protected, locked, paused] = custom.choices();
        assert!(!protected.enabled);
        assert_eq!(protected.hint, Some(fixed(app::Fixed::NoProtected)));
        assert!(locked.enabled && locked.hint.is_none());
        assert!(!paused.enabled && paused.hint.is_none());
    }

    #[test]
    fn the_headline_names_the_state_with_the_time_paused_has_left() {
        let mut paused = view(Protection::Paused);
        paused.paused_left = Some(300);
        let headline = paused.headline(say);
        assert_eq!(
            headline.name,
            Message::ProtectionName {
                protection: Protection::Paused,
                left: "5 minutes left".into(),
            }
        );
        assert_eq!(headline.icon, StateIcon::Paused);
        let locked = view(Protection::Locked).headline(say);
        assert_eq!(
            locked.hint,
            Message::ProtectionHint {
                protection: Protection::Locked,
                left: String::new(),
            }
        );
        assert_eq!(locked.icon, StateIcon::Locked);
    }

    #[test]
    fn a_paused_whose_end_failed_is_an_error_and_never_protected() {
        let mut failed = view(Protection::Protected);
        failed.end_failed = true;
        let headline = failed.headline(say);
        assert_eq!(headline.name, Message::ProtectionFailed);
        assert_eq!(headline.hint, Message::ProtectionEndFailedHint);
        assert_eq!(headline.icon, StateIcon::Failed);
        let banner = failed.banner(say);
        assert_eq!(
            banner.map(|banner| (banner.words, banner.tone, banner.action)),
            Some((Message::ProtectionEndFailedHint, Tone::Error, true))
        );
    }

    #[test]
    fn a_failed_end_is_said_in_place_of_the_state_s_banner_and_custom_still_offers_no_way_back() {
        let mut paused = view(Protection::Paused);
        paused.paused_left = Some(300);
        paused.end_failed = true;
        assert_eq!(
            paused
                .banner(say)
                .map(|banner| (banner.words, banner.tone, banner.action)),
            Some((Message::ProtectionEndFailedHint, Tone::Error, true)),
            "the error, not the Paused banner"
        );
        let mut custom = view(Protection::Custom);
        custom.end_failed = true;
        assert_eq!(
            custom
                .banner(say)
                .map(|banner| (banner.words, banner.tone, banner.action)),
            Some((Message::ProtectionEndFailedHint, Tone::Error, false))
        );
    }

    #[test]
    fn the_banner_shows_while_not_protected_and_custom_offers_no_way_back() {
        assert_eq!(view(Protection::Protected).banner(say), None);
        let locked = view(Protection::Locked).banner(say);
        assert_eq!(
            locked.map(|banner| (banner.words, banner.tone, banner.action)),
            Some((fixed(app::Fixed::LockedBanner), Tone::Information, true))
        );
        let mut paused = view(Protection::Paused);
        paused.paused_left = Some(300);
        paused.helper = false;
        assert_eq!(
            paused
                .banner(say)
                .map(|banner| (banner.words, banner.tone, banner.action)),
            Some((
                Message::Page(Page::App(app::Page::PausedBanner {
                    left: "5 minutes left".into(),
                    helper: false,
                })),
                Tone::Warning,
                true
            ))
        );
        let custom = view(Protection::Custom).banner(say);
        assert_eq!(
            custom.map(|banner| (banner.words, banner.tone, banner.action)),
            Some((fixed(app::Fixed::CustomBanner), Tone::Warning, false))
        );
        // without a baseline that guards, the banner says why there is no Protected to go back to
        let mut unguarded = view(Protection::Custom);
        unguarded.baseline_guarded = false;
        assert_eq!(
            unguarded.banner(say).map(|banner| banner.words),
            Some(Message::Page(Page::App(app::Page::Sentences {
                parts: vec![
                    fixed(app::Fixed::CustomBanner),
                    fixed(app::Fixed::CustomNoProtected)
                ],
            })))
        );
    }
}
