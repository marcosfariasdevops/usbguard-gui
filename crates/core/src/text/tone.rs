//! How grave what the app tells is ([`Tone`]): of a banner, of how a request ended. It comes with the words, so that
//! every frontend tells the same thing the same way; a frontend maps it to its widgets and decides nothing by the words.

/// How grave what is told is, and with it whether it is said in passing or stays ([`Tone::stays`]).
///
/// One event has one tone wherever it is told, of a device, a rule, the protection state or a preset: a password
/// prompt refused or cancelled, and a change not started because another one runs, are a [`Tone::Warning`], since
/// nothing was changed and the user can try again; a call that failed in any other way, or a refusal that left the
/// policy changed, is a [`Tone::Error`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    /// News that asks nothing of the user.
    Information,
    /// What the user asked for went through.
    Positive,
    /// Nothing failed, but it did not go as asked: the user can put it right or try again.
    Warning,
    /// Something failed.
    Error,
}

impl Tone {
    /// Whether what is told stays until the user dismisses it: a failure does. Anything else is said in passing,
    /// where the frontend's toolkit has a way to.
    #[must_use]
    pub const fn stays(self) -> bool {
        matches!(self, Self::Error)
    }
}

#[cfg(test)]
mod tests {
    use super::Tone;

    #[test]
    fn only_a_failure_stays_until_it_is_dismissed() {
        assert!(Tone::Error.stays());
        for tone in [Tone::Information, Tone::Positive, Tone::Warning] {
            assert!(!tone.stays(), "{tone:?}");
        }
    }
}
