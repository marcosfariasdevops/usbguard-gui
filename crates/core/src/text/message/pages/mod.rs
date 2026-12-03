//! The words of the pages, the window and its dialogs, by page group: each group is one file here, with its own
//! messages, so that work on one group's pages does not touch another's.
//!
//! A group's file declares:
//! - its messages without values in one `fixed!` block, a variant each: `Name => tr("@role cue", "Words"),`. A
//!   frontend shows them as they are; the KDE one as the properties of its `Words` object, named after the group and
//!   the variant (`Words.appQuit` for `app::Fixed::Quit`), generated from [`Fixed::all`].
//! - its messages made from values (a count, a name, a detail) as the variants of its `Page` enum, their values as
//!   fields, with their words in `Page::entry` and one of each in `samples`. A frontend makes them with a typed call
//!   (the KDE one through its group's bridge, `crates/app/src/pages/<group>.rs`).
//!
//! Adding a message is a line in its group's file (and, for one with values, a call in the group's bridge), then
//! `sh scripts/i18n/extract.sh`; for the KDE frontend also `sh scripts/dev/box env UPDATE_WORDS=1 cargo test -p usbguard-gui words`, which
//! writes its `Words` bridge again. Every group is registered below; a new group is a `mod` line and a variant in
//! [`Fixed`] and [`Page`].
//!
//! The groups, by the QML pages they hold: `app` the window (`Main.qml`: the drawer, the global actions, its
//! dialogs and the About page's data), the banners and the pieces every page uses (`CommandBox.qml`,
//! `BroadRules.qml`); `devices` the Devices, Rules and Activity pages; `presets` the Presets page and the pages of a
//! preset's rules and text; `ports_settings` the Ports and Settings pages; `guide` the first-run and setup pages
//! (`GeneratePolicyPage.qml`, `GuidePage.qml`, the not-installed, not-running, incompatible and reads-denied pages,
//! `InterruptedChangePage.qml`). Words more than one group uses are `app`'s.

#[cfg(all(test, feature = "catalog"))]
use super::Message;
use crate::text::Entry;

/// Declares a group's messages without values: the enum `Fixed`, with `ALL`, `name` and `entry`. Each line is
/// `Variant => entry,`, the entry made with `tr` or `trn` and literals, which is what extraction reads.
macro_rules! fixed {
    ($( $(#[doc = $doc:literal])* $variant:ident => $entry:expr ),* $(,)?) => {
        /// The group's words without values.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Fixed {
            $( $(#[doc = $doc])* $variant, )*
        }

        impl Fixed {
            /// Every one, in the order they are declared.
            pub const ALL: &[Self] = &[$(Self::$variant),*];

            /// The variant's name, which a frontend names it by.
            #[must_use]
            pub const fn name(self) -> &'static str {
                match self {
                    $(Self::$variant => stringify!($variant)),*
                }
            }

            /// The words before translation.
            #[must_use]
            pub fn entry(self) -> $crate::text::Entry {
                match self {
                    $(Self::$variant => $entry),*
                }
            }
        }
    };
}

pub mod app;
pub mod devices;
pub mod guide;
pub mod ports_settings;
pub mod presets;

/// The groups' modules, in the order of [`Fixed`].
pub const GROUPS: [&str; 5] = ["app", "devices", "presets", "ports_settings", "guide"];

/// A page's words without values: a group and its variant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fixed {
    App(app::Fixed),
    Devices(devices::Fixed),
    Presets(presets::Fixed),
    PortsSettings(ports_settings::Fixed),
    Guide(guide::Fixed),
}

impl Fixed {
    /// Every one, group by group in the order above, each group's in the order its file declares them.
    #[must_use]
    pub fn all() -> Vec<Self> {
        let app = app::Fixed::ALL.iter().copied().map(Self::App);
        let devices = devices::Fixed::ALL.iter().copied().map(Self::Devices);
        let presets = presets::Fixed::ALL.iter().copied().map(Self::Presets);
        let ports_settings = ports_settings::Fixed::ALL
            .iter()
            .copied()
            .map(Self::PortsSettings);
        let guide = guide::Fixed::ALL.iter().copied().map(Self::Guide);
        app.chain(devices)
            .chain(presets)
            .chain(ports_settings)
            .chain(guide)
            .collect()
    }

    /// The group's module and the variant's name: `("app", "Quit")`.
    #[must_use]
    pub const fn name(self) -> (&'static str, &'static str) {
        match self {
            Self::App(fixed) => ("app", fixed.name()),
            Self::Devices(fixed) => ("devices", fixed.name()),
            Self::Presets(fixed) => ("presets", fixed.name()),
            Self::PortsSettings(fixed) => ("ports_settings", fixed.name()),
            Self::Guide(fixed) => ("guide", fixed.name()),
        }
    }

    /// The words before translation.
    #[must_use]
    pub fn entry(self) -> Entry {
        match self {
            Self::App(fixed) => fixed.entry(),
            Self::Devices(fixed) => fixed.entry(),
            Self::Presets(fixed) => fixed.entry(),
            Self::PortsSettings(fixed) => fixed.entry(),
            Self::Guide(fixed) => fixed.entry(),
        }
    }
}

/// A page's words made from values: a group and its message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Page {
    App(app::Page),
    Devices(devices::Page),
    Presets(presets::Page),
    PortsSettings(ports_settings::Page),
    Guide(guide::Page),
}

impl Page {
    /// The words before translation, with their values.
    #[must_use]
    pub fn entry(&self) -> Entry {
        match self {
            Self::App(page) => page.entry(),
            Self::Devices(page) => page.entry(),
            Self::Presets(page) => page.entry(),
            Self::PortsSettings(page) => page.entry(),
            Self::Guide(page) => page.entry(),
        }
    }
}

/// Every message without values and one of each with values, for the tests that hold every message to the rules.
#[cfg(all(test, feature = "catalog"))]
pub(super) fn samples() -> Vec<Message> {
    let mut all: Vec<Message> = Fixed::all().into_iter().map(Message::Fixed).collect();
    all.extend(app::samples());
    all.extend(devices::samples());
    all.extend(presets::samples());
    all.extend(ports_settings::samples());
    all.extend(guide::samples());
    all
}
