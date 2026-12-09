//! What the dialogs of the Ports page offer and say (#368): the side list and how a choice maps back to a side,
//! which way the move buttons go, the rule template's state with its words and which of its buttons work, and the
//! layout dialog's title, hint, button and first name. A frontend shows what these give; it chooses no word and no
//! offer.

use super::templates::Applied;
use super::{Layouts, Side};
use crate::text::Message;
use crate::text::pages::{self, ports_settings as ps};

const fn fixed(fixed: ps::Fixed) -> Message {
    Message::Fixed(pages::Fixed::PortsSettings(fixed))
}

fn page(page: ps::Page) -> Message {
    Message::Page(pages::Page::PortsSettings(page))
}

/// The side list of a port's dialog: the firmware's side first, then each side of [`Side::ALL`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SideChoices {
    firmware: Option<Side>,
}

impl SideChoices {
    /// The list of a port that the firmware puts on `firmware`, or on none.
    #[must_use]
    pub const fn new(firmware: Option<Side>) -> Self {
        Self { firmware }
    }

    /// What each choice says, in order; the first is the firmware's.
    #[must_use]
    pub fn labels(&self) -> Vec<Message> {
        std::iter::once(Message::firmware_side(self.firmware))
            .chain(Side::ALL.map(Message::PortSide))
            .collect()
    }

    /// The choice that stands for the user's `side`: the firmware's (the first) for none.
    #[must_use]
    pub fn index_of(side: Option<Side>) -> usize {
        side.and_then(|side| Side::ALL.iter().position(|each| *each == side))
            .map_or(0, |at| at + 1)
    }

    /// The side the choice at `index` stands for: none for the firmware's, and for an index past the list.
    #[must_use]
    pub fn side_at(index: usize) -> Option<Side> {
        index
            .checked_sub(1)
            .and_then(|at| Side::ALL.get(at).copied())
    }
}

/// Which way a port moves along its side, which decides the icons of its buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Along {
    /// Left and right: the ports of the back and the front.
    Across,
    /// Up and down: the ports of the other sides, and one with no side.
    Down,
}

/// The two buttons that move a port along its side.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Moves {
    pub along: Along,
    /// The button that moves the port to an earlier place (left, up).
    pub earlier: Message,
    /// The button that moves it to a later one (right, down).
    pub later: Message,
    /// A port with no side drawn has nothing to move along.
    pub enabled: bool,
}

impl Moves {
    /// The buttons of a port drawn on `drawn` ([`super::Entry::drawn_side`]).
    #[must_use]
    pub fn of(drawn: Option<Side>) -> Self {
        let across = drawn.is_some_and(Side::across);
        let (along, earlier, later) = if across {
            (Along::Across, ps::Fixed::MoveLeft, ps::Fixed::MoveRight)
        } else {
            (Along::Down, ps::Fixed::MoveUp, ps::Fixed::MoveDown)
        };
        Self {
            along,
            earlier: fixed(earlier),
            later: fixed(later),
            enabled: drawn.is_some(),
        }
    }
}

/// A button of the dialog: its words, and whether it works now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Button {
    pub label: Message,
    pub enabled: bool,
}

fn button(word: ps::Fixed, enabled: bool) -> Button {
    Button {
        label: fixed(word),
        enabled,
    }
}

/// What the dialog says of a port's rule template in the active preset, and what it offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TemplateView {
    /// There is no active preset to write a template into: what to do about it, and the way to the Presets page.
    NoPreset { sentence: Message, go: Message },
    /// There is one.
    Preset(Box<TemplateOffer>),
}

/// The template of a port when there is an active preset.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TemplateOffer {
    /// What the port's template does, or that it has none.
    pub sentence: Message,
    /// Present when the computer names the port differently since the template was written.
    pub stale: Option<Stale>,
    pub block: Button,
    pub devices: Button,
    pub kind: Button,
    /// Works only while the port has a template.
    pub remove: Button,
    /// That the template goes first in the preset, by the preset's name.
    pub written_first: Message,
}

/// The warning of a template that no longer matches its port, with the button that repairs it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stale {
    pub warning: Message,
    pub regenerate: Button,
}

impl TemplateView {
    /// What the dialog of a port says of its template: `preset` is the active preset's name, `applied` the template
    /// the port has in it, and `idle` whether no template waits for its answer, which the buttons that write need.
    #[must_use]
    pub fn of(preset: Option<&str>, applied: Option<&Applied>, idle: bool) -> Self {
        let Some(preset) = preset else {
            return Self::NoPreset {
                sentence: fixed(ps::Fixed::NoActivePreset),
                go: fixed(ps::Fixed::GoToPresets),
            };
        };
        Self::Preset(Box::new(TemplateOffer {
            sentence: applied
                .map_or_else(|| fixed(ps::Fixed::NoTemplate), Message::template_sentence),
            stale: applied.is_some_and(|applied| applied.stale).then(|| Stale {
                warning: fixed(ps::Fixed::TemplateStale),
                regenerate: button(ps::Fixed::Regenerate, idle),
            }),
            block: button(ps::Fixed::BlockEverything, idle),
            devices: button(ps::Fixed::OnlyDevices, idle),
            kind: button(ps::Fixed::OnlyKind, idle),
            remove: button(ps::Fixed::RemoveTemplate, idle && applied.is_some()),
            written_first: page(ps::Page::WrittenFirst {
                preset: preset.to_owned(),
            }),
        }))
    }
}

/// Whether "Only devices I list" can be written with `ticked` devices ticked: it needs one.
#[must_use]
pub const fn devices_usable(ticked: usize) -> bool {
    ticked > 0
}

/// What the layout dialog asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutAsk {
    /// A layout that starts with the ports where the firmware puts them.
    New,
    /// A copy of the active layout.
    Duplicate,
    /// A new name for the active layout.
    Rename,
}

/// The layout dialog: its words and the name it starts with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayoutDialog {
    pub ask: LayoutAsk,
    /// The index of the layout to rename, for [`LayoutAsk::Rename`].
    pub renames: Option<usize>,
    pub title: Message,
    pub hint: Message,
    /// The button that does it.
    pub button: Message,
    /// What the name field starts with: the layout's own name to rename it, else nothing.
    pub first_name: String,
}

impl LayoutDialog {
    /// The dialog for `ask` over `layouts`; `None` to rename when there is no layout.
    #[must_use]
    pub fn of(ask: LayoutAsk, layouts: &Layouts) -> Option<Self> {
        let active = layouts.active_index();
        let current = layouts.current();
        let (title, hint, button) = match ask {
            LayoutAsk::Rename => {
                active?;
                (
                    fixed(ps::Fixed::RenameLayoutTitle),
                    fixed(ps::Fixed::RenameLayoutHint),
                    fixed(ps::Fixed::Rename),
                )
            }
            LayoutAsk::Duplicate => (
                fixed(ps::Fixed::DuplicateLayoutTitle),
                page(ps::Page::DuplicateLayoutHint {
                    layout: current.map_or_else(String::new, |layout| {
                        crate::text::port_text::layout_name(&layout.name)
                    }),
                }),
                fixed(ps::Fixed::Create),
            ),
            LayoutAsk::New => (
                fixed(ps::Fixed::NewLayoutTitle),
                fixed(ps::Fixed::NewLayoutHint),
                fixed(ps::Fixed::Create),
            ),
        };
        Some(Self {
            ask,
            renames: active.filter(|_| ask == LayoutAsk::Rename),
            title,
            hint,
            button,
            first_name: current
                .filter(|_| ask == LayoutAsk::Rename)
                .map_or_else(String::new, |layout| layout.name.clone()),
        })
    }
}

#[cfg(test)]
#[path = "dialog_tests.rs"]
mod tests;
