//! Which page the window shows: the section the user chose, or the guide page the state calls for over it
//! ([`Guide::over`]). A frontend maps the answer to its page.

use crate::Guide;

/// A section of the window. A frontend that has no page for one (Settings in a dialog, say) never asks for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Devices,
    Rules,
    Presets,
    Ports,
    Activity,
    Settings,
    About,
}

impl Section {
    pub const ALL: [Self; 7] = [
        Self::Devices,
        Self::Rules,
        Self::Presets,
        Self::Ports,
        Self::Activity,
        Self::Settings,
        Self::About,
    ];

    /// A stable name a frontend names its page by.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Devices => "devices",
            Self::Rules => "rules",
            Self::Presets => "presets",
            Self::Ports => "ports",
            Self::Activity => "activity",
            Self::Settings => "settings",
            Self::About => "about",
        }
    }

    /// The section a frontend's word names; any other is Devices, the first one.
    #[must_use]
    pub fn from_key(key: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|section| section.key() == key)
            .unwrap_or(Self::Devices)
    }

    /// The section shows the daemon's devices or policy, so it has nothing to show until the daemon is reached and
    /// set up. The others read no state of the daemon and stay open beside a guide page.
    const fn reads_daemon(self) -> bool {
        matches!(self, Self::Devices | Self::Rules | Self::Ports)
    }
}

impl Guide {
    /// The guide page the window shows in place of `section`; [`Guide::None`] when the section's own page shows.
    #[must_use]
    pub const fn over(self, section: Section) -> Self {
        match self {
            Self::None => Self::None,
            // an unfinished change shows over every section: applying a preset may have left it
            Self::Interrupted => self,
            Self::NotInstalled
            | Self::NotRunning
            | Self::Incompatible
            | Self::ReadsDenied
            | Self::Checking
            | Self::Generate => {
                if section.reads_daemon() {
                    self
                } else {
                    Self::None
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Section;
    use crate::Guide;

    const GUIDES: [Guide; 7] = [
        Guide::NotInstalled,
        Guide::NotRunning,
        Guide::Incompatible,
        Guide::ReadsDenied,
        Guide::Checking,
        Guide::Interrupted,
        Guide::Generate,
    ];

    #[test]
    fn the_pages_that_explain_the_connection_have_core_s_content() {
        use usbguard_gui_core::first_run::Explained;
        let explained: Vec<Explained> = GUIDES.into_iter().filter_map(Guide::explained).collect();
        assert_eq!(explained, Explained::ALL);
        assert_eq!(Guide::None.explained(), None);
    }

    #[test]
    fn a_guide_page_covers_the_sections_that_read_the_daemon() {
        for guide in GUIDES {
            for section in [Section::Devices, Section::Rules, Section::Ports] {
                assert_eq!(guide.over(section), guide, "{guide:?} over {section:?}");
            }
        }
    }

    #[test]
    fn the_other_sections_stay_open_beside_a_guide_page_but_not_beside_an_interrupted_change() {
        for guide in GUIDES {
            for section in [
                Section::Presets,
                Section::Activity,
                Section::Settings,
                Section::About,
            ] {
                let wanted = if guide == Guide::Interrupted {
                    Guide::Interrupted
                } else {
                    Guide::None
                };
                assert_eq!(guide.over(section), wanted, "{guide:?} over {section:?}");
            }
        }
    }

    #[test]
    fn without_a_guide_page_every_section_shows_its_own() {
        for section in Section::ALL {
            assert_eq!(Guide::None.over(section), Guide::None, "{section:?}");
        }
    }

    #[test]
    fn a_section_is_named_by_its_key() {
        for section in Section::ALL {
            assert_eq!(Section::from_key(section.key()), section);
        }
        assert_eq!(Section::from_key("nonsense"), Section::Devices);
    }
}
