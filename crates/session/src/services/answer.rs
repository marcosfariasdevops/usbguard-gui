//! How a request ended ([`Answer`]): what went wrong, if anything ([`Problem`]), and what to tell
//! the user.

use usbguard_gui_core::active;
use usbguard_gui_core::daemon::Error as DaemonError;
use usbguard_gui_core::editor::EditError;
use usbguard_gui_core::first_run::Failure;
use usbguard_gui_core::presets::{Error, ImportError, NameProblem, StoreError};
use usbguard_gui_core::text::{Message, Tone};

/// Why a request did not go through, as far as a frontend decides by it (an icon, a dialog, a
/// question). The words are the answer's message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    /// The daemon has rules by now: there is no first policy to write.
    NotEmpty,
    /// No device was chosen.
    NothingChosen,
    /// No keyboard or mouse would keep working: the user confirms first.
    Lockout,
    /// An earlier change left a record: it is settled first.
    Pending,
    /// The record of a change under way could not be read, written or deleted.
    Journal,
    /// The password prompt was dismissed or refused.
    Denied,
    /// `USBGuard` is not running.
    NotRunning,
    /// The Helper is not there.
    NoHelper,
    /// A failure of the system with nothing a frontend decides by.
    Error,
    /// The daemon refused a rule.
    Rejected,
    /// No such preset or rule (it may have been removed meanwhile).
    NotFound,
    /// The preset has lines the parser does not understand.
    Unparsed,
    /// Paused is on.
    Paused,
    /// The preset is a draft, and only a saved one is applied.
    NotSaved,
    EmptyName,
    InvalidName,
    NameTaken,
    /// A file or the store cannot be written.
    Unwritable,
    /// The Helper's store is not safe to use.
    UnsafeStore,
    InvalidId,
    /// A stored preset is damaged.
    Damaged,
    /// A save of an existing preset under another name.
    NameDiffers,
    /// The store is full.
    Full,
    /// The rules are not a rule set the store takes.
    InvalidRules,
    /// What was edited or saved changed meanwhile.
    Changed,
    /// A file to import cannot be read.
    Unreadable,
    NotRegular,
    TooLarge,
    TooManyRules,
    NotUtf8,
    Nul,
    /// A text is not a rule.
    InvalidRule,
    /// An imported file could not be made a preset.
    Preset,
    /// A rule cannot move further: it is the first or the last one.
    AtEdge,
    /// Nothing was typed.
    Empty,
    NotOneRule,
    /// The rule decides nothing.
    NotDeciding,
    /// The device is no longer connected.
    Gone,
}

impl Problem {
    /// How grave it is, unless the answer says otherwise ([`Answer::tone`]): what the user can put right (a
    /// name, a preset that went away) or try again (a password prompt refused or cancelled, as [`Tone`] rules) is
    /// a warning, a rule that is already where the move would take it is news, and anything else an error of the
    /// system.
    #[must_use]
    pub const fn tone(self) -> Tone {
        match self {
            Self::AtEdge => Tone::Information,
            Self::NotFound
            | Self::EmptyName
            | Self::InvalidName
            | Self::NameTaken
            | Self::Denied => Tone::Warning,
            _ => Tone::Error,
        }
    }

    const fn of_name(problem: NameProblem) -> Self {
        match problem {
            NameProblem::Empty => Self::EmptyName,
            NameProblem::Invalid => Self::InvalidName,
            NameProblem::Taken => Self::NameTaken,
        }
    }

    /// How a change through the Helper failed.
    pub(super) fn of_helper(error: &DaemonError) -> Self {
        match error {
            DaemonError::NotAuthorized => Self::Denied,
            DaemonError::NotRunning | DaemonError::NotReady => Self::NoHelper,
            DaemonError::Refused(message) => Self::of_store_key(StoreError::key_of(message)),
            _ => Self::Error,
        }
    }

    /// The store's refusal, by the name its message starts with ([`StoreError::key`]);
    /// [`Self::Error`] for one this app does not know.
    fn of_store_key(key: &str) -> Self {
        match key {
            "unsafeStore" => Self::UnsafeStore,
            "unwritable" => Self::Unwritable,
            "invalidId" => Self::InvalidId,
            "notFound" => Self::NotFound,
            "damaged" => Self::Damaged,
            "emptyName" => Self::EmptyName,
            "invalidName" => Self::InvalidName,
            "nameTaken" => Self::NameTaken,
            "nameDiffers" => Self::NameDiffers,
            "full" => Self::Full,
            "invalidRules" => Self::InvalidRules,
            "changed" => Self::Changed,
            _ => Self::Error,
        }
    }
}

impl From<&Failure> for Problem {
    fn from(failure: &Failure) -> Self {
        match failure {
            Failure::NotEmpty => Self::NotEmpty,
            Failure::NothingChosen => Self::NothingChosen,
            Failure::Lockout(_) => Self::Lockout,
            Failure::Pending => Self::Pending,
            Failure::Journal(_) => Self::Journal,
            Failure::Daemon {
                error: DaemonError::NotAuthorized,
                ..
            } => Self::Denied,
            Failure::Daemon {
                error: DaemonError::NotRunning | DaemonError::NotReady,
                ..
            } => Self::NotRunning,
            Failure::Daemon { .. } => Self::Error,
            Failure::Rejected { .. } => Self::Rejected,
        }
    }
}

impl From<&active::Failure> for Problem {
    fn from(failure: &active::Failure) -> Self {
        match failure {
            active::Failure::NotFound => Self::NotFound,
            active::Failure::Unparsed(_) => Self::Unparsed,
            active::Failure::Paused => Self::Paused,
            active::Failure::Change(failure) => failure.into(),
        }
    }
}

impl From<&Error> for Problem {
    fn from(error: &Error) -> Self {
        match error {
            Error::Name(problem) => Self::of_name(*problem),
            Error::NotFound => Self::NotFound,
            Error::Unwritable(_) => Self::Unwritable,
            Error::Unparsed(_) => Self::Unparsed,
        }
    }
}

impl From<&ImportError> for Problem {
    fn from(error: &ImportError) -> Self {
        match error {
            ImportError::Unreadable(_) => Self::Unreadable,
            ImportError::NotRegular => Self::NotRegular,
            ImportError::TooLarge => Self::TooLarge,
            ImportError::TooManyRules => Self::TooManyRules,
            ImportError::NotUtf8 => Self::NotUtf8,
            ImportError::Nul => Self::Nul,
            ImportError::Invalid(_) => Self::InvalidRule,
            ImportError::Preset(_) => Self::Preset,
        }
    }
}

impl From<&EditError> for Problem {
    fn from(error: &EditError) -> Self {
        match error {
            EditError::NotFound => Self::NotFound,
            EditError::Changed => Self::Changed,
            EditError::AtEdge => Self::AtEdge,
            EditError::Empty => Self::Empty,
            EditError::NotOneRule => Self::NotOneRule,
            EditError::Invalid(_) => Self::InvalidRule,
            EditError::Nul => Self::Nul,
            EditError::NotDeciding => Self::NotDeciding,
            EditError::Gone => Self::Gone,
            EditError::TooLarge => Self::TooLarge,
            EditError::TooManyRules => Self::TooManyRules,
            EditError::Lockout { .. } => Self::Lockout,
            EditError::Unwritable(_) => Self::Unwritable,
        }
    }
}

/// How a request ended: `problem` is why it did not go through, which a frontend decides by (a
/// dialog, a question), none when it did; `message` is what to tell the user, if anything, and
/// `tone` how: how grave it is, and with it whether it is said in passing or stays
/// ([`Tone::stays`]). A frontend shows the message as the tone says and chooses neither.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    pub problem: Option<Problem>,
    pub message: Option<Message>,
    pub tone: Tone,
}

impl Answer {
    /// The request went through.
    #[must_use]
    pub const fn done(message: Option<Message>) -> Self {
        Self {
            problem: None,
            message,
            tone: Tone::Positive,
        }
    }

    /// The request did not go through.
    #[must_use]
    pub fn failed(problem: impl Into<Problem>, message: Option<Message>) -> Self {
        let problem = problem.into();
        Self {
            problem: Some(problem),
            message,
            tone: problem.tone(),
        }
    }

    /// The same answer, told as a warning: what it tells is put right by the user, or on the page
    /// that follows.
    #[must_use]
    pub const fn warning(mut self) -> Self {
        self.tone = Tone::Warning;
        self
    }

    /// Whether the request went through.
    #[must_use]
    pub const fn is_done(&self) -> bool {
        self.problem.is_none()
    }

    /// What to tell about an interrupted change whose journal could not be read, `None` for any
    /// other answer.
    #[must_use]
    pub fn journal_problem(&self) -> Option<&Message> {
        if self.problem == Some(Problem::Journal) {
            self.message.as_ref()
        } else {
            None
        }
    }
}
