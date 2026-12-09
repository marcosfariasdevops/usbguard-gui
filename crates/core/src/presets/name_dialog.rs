//! The dialog that asks a preset's name (#368): its title, button, first name and whether the name typed can be used,
//! for each thing it is asked for. A frontend shows what this gives; it chooses no word, trims nothing and knows no
//! name that is refused.

use super::Presets;
use crate::text::pages;
use crate::text::pages::presets::{Fixed, Page};
use crate::text::{Message, current};

const fn fixed(fixed: Fixed) -> Message {
    Message::Fixed(pages::Fixed::Presets(fixed))
}

/// What the dialog is asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NameMode {
    /// A preset with rules typed in.
    New,
    /// A preset that allows the connected devices.
    Generate,
    /// Another name for a preset.
    Rename,
    /// A copy of a preset.
    Duplicate,
    /// The rules `USBGuard` has now, saved as a preset.
    SaveLive,
}

/// The name dialog for one thing it is asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NameDialog {
    pub mode: NameMode,
    pub title: Message,
    /// The button that does it.
    pub button: Message,
    /// What the dialog says above the field, when it has something to say.
    pub explained: Option<Message>,
    /// What the field starts with.
    pub default_name: String,
    /// Whether the dialog also takes the preset's rules.
    pub takes_rules: bool,
    /// The preset whose own name does not count as taken: the one renamed.
    except: Option<String>,
}

/// Whether the name typed can be used, and what to tell beside the field if it cannot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NameCheck {
    pub usable: bool,
    /// Nothing for a name that is blank, or while there are no presets to check against.
    pub problem: Option<Message>,
}

impl NameDialog {
    /// The dialog for `mode`; `id` and `name` are the preset renamed or duplicated, and ignored by the others.
    #[must_use]
    pub fn of(mode: NameMode, id: &str, name: &str) -> Self {
        let (title, button) = match mode {
            NameMode::New => (Fixed::NewTitle, Fixed::Create),
            NameMode::Generate => (Fixed::GenerateTitle, Fixed::Generate),
            NameMode::Rename => (Fixed::RenameTitle, Fixed::Rename),
            NameMode::Duplicate => (Fixed::DuplicateTitle, Fixed::Duplicate),
            NameMode::SaveLive => (Fixed::SaveLiveTitle, Fixed::Save),
        };
        let default_name = match mode {
            NameMode::New => String::new(),
            NameMode::Generate => current().show(&fixed(Fixed::DefaultGenerated)).text,
            NameMode::Rename => name.to_owned(),
            NameMode::Duplicate => {
                current()
                    .show(&Message::Page(pages::Page::Presets(Page::CopyName {
                        preset: name.to_owned(),
                    })))
                    .text
            }
            NameMode::SaveLive => current().show(&fixed(Fixed::DefaultCurrent)).text,
        };
        Self {
            mode,
            title: fixed(title),
            button: fixed(button),
            explained: (mode == NameMode::Generate).then(|| fixed(Fixed::GenerateExplained)),
            default_name,
            takes_rules: mode == NameMode::New,
            except: (mode == NameMode::Rename).then(|| id.to_owned()),
        }
    }

    /// The name as it is kept: the blanks around it do not count.
    #[must_use]
    pub fn trimmed(name: &str) -> &str {
        name.trim()
    }

    /// Whether `name` can be used among `presets`, and why not. Renaming a preset to its own name is fine.
    #[must_use]
    pub fn check(&self, presets: Option<&Presets>, name: &str) -> NameCheck {
        check_among(self.except.as_deref(), presets, name)
    }

    /// [`NameDialog::check`] for the dialog of `mode` over the preset `id`, without making the dialog's words.
    #[must_use]
    pub fn check_for(mode: NameMode, id: &str, presets: Option<&Presets>, name: &str) -> NameCheck {
        check_among((mode == NameMode::Rename).then_some(id), presets, name)
    }
}

fn check_among(except: Option<&str>, presets: Option<&Presets>, name: &str) -> NameCheck {
    let Some(presets) = presets else {
        return NameCheck {
            usable: false,
            problem: None,
        };
    };
    let problem = presets.name_problem(name, except);
    NameCheck {
        usable: problem.is_none(),
        problem: problem.and_then(Message::name_problem),
    }
}

#[cfg(test)]
#[path = "name_dialog_tests.rs"]
mod tests;
