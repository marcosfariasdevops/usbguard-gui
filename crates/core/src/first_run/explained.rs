//! The pages that explain a state of the connection the app cannot work in: what each one says and offers, as
//! data a frontend renders. A page has a title, an emblem, a heading, an explanation and then its pieces in
//! order: commands to copy ([`super::commands`], never run by the app, ADR 0004) and lines of text between them.

use super::commands;
use crate::text::Message;
use crate::text::pages::{self, guide::Fixed};

/// A state of the connection that has a page of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Explained {
    /// `USBGuard` or its D-Bus service is not installed.
    NotInstalled,
    /// The service is installed and has no owner on the bus.
    NotRunning,
    /// The service answers but is older than the app supports.
    Incompatible,
    /// The daemon answers, but polkit refuses this session the reads.
    ReadsDenied,
}

/// What a page's icon stands for; a frontend maps it to a name of its icon theme.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Emblem {
    /// Something to install.
    Install,
    /// Something to start.
    Start,
    /// Something is wrong with what is there.
    Warning,
}

/// One piece of a page below its explanation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Piece {
    /// A command to copy, under what it is for when it says.
    Command {
        label: Option<Message>,
        command: &'static str,
    },
    /// A line of text.
    Line(Message),
}

/// What a page says, top to bottom.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Content {
    /// The window's title while the page shows.
    pub title: Message,
    pub emblem: Emblem,
    pub heading: Message,
    pub explanation: Message,
    pub pieces: Vec<Piece>,
}

/// The distribution families, in the order of [`commands::INSTALL`].
const FAMILIES: [Fixed; 3] = [Fixed::Fedora, Fixed::DebianUbuntu, Fixed::Arch];

const fn words(fixed: Fixed) -> Message {
    Message::Fixed(pages::Fixed::Guide(fixed))
}

const fn command(label: Fixed, command: &'static str) -> Piece {
    Piece::Command {
        label: Some(words(label)),
        command,
    }
}

impl Explained {
    pub const ALL: [Self; 4] = [
        Self::NotInstalled,
        Self::NotRunning,
        Self::Incompatible,
        Self::ReadsDenied,
    ];

    /// The page for this state.
    #[must_use]
    pub fn content(self) -> Content {
        match self {
            Self::NotInstalled => Content {
                title: words(Fixed::InstallTitle),
                emblem: Emblem::Install,
                heading: words(Fixed::NotInstalled),
                explanation: words(Fixed::NotInstalledText),
                pieces: FAMILIES
                    .into_iter()
                    .zip(commands::INSTALL)
                    .map(|(family, (_, install))| command(family, install))
                    .collect(),
            },
            Self::NotRunning => Content {
                title: words(Fixed::StartTitle),
                emblem: Emblem::Start,
                heading: words(Fixed::NotRunning),
                explanation: words(Fixed::NotRunningText),
                pieces: vec![
                    command(Fixed::CreateThenStart, commands::SETUP),
                    Piece::Line(words(Fixed::WhenDone)),
                    Piece::Command {
                        label: None,
                        command: commands::DIAGNOSE,
                    },
                ],
            },
            Self::Incompatible => Content {
                title: words(Fixed::UpdateTitle),
                emblem: Emblem::Warning,
                heading: words(Fixed::Incompatible),
                explanation: words(Fixed::IncompatibleText),
                pieces: vec![command(Fixed::ShowVersion, commands::VERSION)],
            },
            Self::ReadsDenied => Content {
                title: words(Fixed::AllowReadingTitle),
                emblem: Emblem::Warning,
                heading: words(Fixed::ReadsDenied),
                explanation: words(Fixed::ReadsDeniedText),
                pieces: vec![command(Fixed::AllowReading, commands::ALLOW_READS)],
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Content, Emblem, Explained, Fixed, Piece, commands, words};

    fn commands_of(content: &Content) -> Vec<(Option<Fixed>, &'static str)> {
        content
            .pieces
            .iter()
            .filter_map(|piece| match piece {
                Piece::Command { label, command } => Some((
                    Fixed::ALL
                        .iter()
                        .copied()
                        .find(|fixed| label.as_ref() == Some(&words(*fixed))),
                    *command,
                )),
                Piece::Line(_) => None,
            })
            .collect()
    }

    #[test]
    fn each_family_gets_its_own_package_manager() {
        let content = Explained::NotInstalled.content();
        assert_eq!(content.emblem, Emblem::Install);
        let commands = commands_of(&content);
        let managers = [
            (Fixed::Fedora, "dnf"),
            (Fixed::DebianUbuntu, "apt"),
            (Fixed::Arch, "pacman"),
        ];
        assert_eq!(commands.len(), managers.len());
        for ((label, command), (family, manager)) in commands.into_iter().zip(managers) {
            assert_eq!(label, Some(family));
            assert!(command.contains(manager), "{command}");
        }
    }

    #[test]
    fn not_running_offers_the_setup_then_how_to_see_why_it_did_not_start() {
        let content = Explained::NotRunning.content();
        assert_eq!(content.emblem, Emblem::Start);
        assert_eq!(
            content.pieces,
            [
                Piece::Command {
                    label: Some(words(Fixed::CreateThenStart)),
                    command: commands::SETUP,
                },
                Piece::Line(words(Fixed::WhenDone)),
                Piece::Command {
                    label: None,
                    command: commands::DIAGNOSE,
                },
            ]
        );
    }

    #[test]
    fn a_service_that_is_there_and_cannot_be_used_is_a_warning_with_one_command() {
        for (explained, label, command) in [
            (
                Explained::Incompatible,
                Fixed::ShowVersion,
                commands::VERSION,
            ),
            (
                Explained::ReadsDenied,
                Fixed::AllowReading,
                commands::ALLOW_READS,
            ),
        ] {
            let content = explained.content();
            assert_eq!(content.emblem, Emblem::Warning, "{explained:?}");
            assert_eq!(commands_of(&content), [(Some(label), command)]);
        }
    }

    #[test]
    fn every_page_has_its_own_title_and_heading() {
        let contents: Vec<Content> = Explained::ALL.into_iter().map(Explained::content).collect();
        for (at, content) in contents.iter().enumerate() {
            assert_ne!(content.pieces, []);
            for other in &contents[at + 1..] {
                assert_ne!(content.title, other.title);
                assert_ne!(content.heading, other.heading);
                assert_ne!(content.explanation, other.explanation);
            }
        }
    }
}
