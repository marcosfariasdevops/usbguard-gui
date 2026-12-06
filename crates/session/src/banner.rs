//! A banner over every page: what it says, how grave it is and whether it offers its action. The connection's one
//! is made here; the protection state's is [`crate::ProtectionView::banner`]. A frontend shows it and decides
//! nothing about it.

use usbguard_gui_core::connection::State;
use usbguard_gui_core::text::Message;
use usbguard_gui_core::text::pages::{self, Page, app};

/// How grave what a banner says is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Information,
    Warning,
    Error,
}

impl Tone {
    /// A stable name a frontend picks its look by.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Information => "information",
            Self::Warning => "warning",
            Self::Error => "error",
        }
    }
}

/// A banner, while there is something to say.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Banner {
    pub words: Message,
    pub tone: Tone,
    /// The banner offers its action: Retry on the connection's, Back to Protected on the protection state's.
    pub action: bool,
}

/// A word of the window and its banners.
pub(crate) const fn fixed(fixed: app::Fixed) -> Message {
    Message::Fixed(pages::Fixed::App(fixed))
}

/// Where the app stands with `USBGuard`, while it is not connected; `None` once it is.
#[must_use]
pub fn connection_banner(state: &State) -> Option<Banner> {
    let words = match state {
        State::Connected { .. } => return None,
        State::Connecting => fixed(app::Fixed::Connecting),
        State::NotRunning => fixed(app::Fixed::NotRunning),
        State::NotInstalled => fixed(app::Fixed::NotInstalled),
        State::Incompatible(_) => Message::Page(Page::App(app::Page::NotSupported)),
        State::ReadsDenied => fixed(app::Fixed::ReadsDenied),
        State::Error(detail) if detail.is_empty() => fixed(app::Fixed::NoAnswer),
        State::Error(detail) => Message::Page(Page::App(app::Page::NotConnected {
            detail: detail.clone(),
        })),
    };
    // while it connects there is nothing to retry: the banner only says so
    let connecting = matches!(state, State::Connecting);
    Some(Banner {
        words,
        tone: if connecting {
            Tone::Information
        } else {
            Tone::Warning
        },
        action: !connecting,
    })
}

#[cfg(test)]
mod tests {
    use usbguard_gui_core::connection::State;

    use super::{Tone, connection_banner};

    #[test]
    fn the_connection_banner_shows_until_connected_and_offers_retry_once_it_stopped_trying() {
        assert_eq!(
            connection_banner(&State::Connected { devices: vec![] }),
            None
        );
        let connecting = connection_banner(&State::Connecting);
        assert_eq!(
            connecting.map(|banner| (banner.tone, banner.action)),
            Some((Tone::Information, false)),
            "nothing to retry while it connects"
        );
        let mut words = Vec::new();
        for state in [
            State::NotRunning,
            State::NotInstalled,
            State::Incompatible("old".into()),
            State::ReadsDenied,
            State::Error(String::new()),
            State::Error("refused".into()),
        ] {
            let banner = connection_banner(&state);
            assert_eq!(
                banner.as_ref().map(|banner| (banner.tone, banner.action)),
                Some((Tone::Warning, true)),
                "{state:?}"
            );
            words.extend(banner.map(|banner| banner.words));
        }
        let all = words.len();
        words.dedup();
        assert_eq!(words.len(), all, "each state has its own words");
    }
}
