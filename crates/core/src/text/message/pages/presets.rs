//! The Presets page and the pages of a preset's rules and text. See [`super`] for how a group declares its words.

#[cfg(all(test, feature = "catalog"))]
use crate::text::Message;

fixed! {}

/// The words of these pages made from values.
// why: a group's pages hand their words over one by one; the enum is there to add to
#[expect(
    clippy::empty_enums,
    reason = "no message of these pages has values yet"
)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Page {}

impl Page {
    /// The words before translation, with their values.
    #[must_use]
    pub fn entry(&self) -> crate::text::Entry {
        match *self {}
    }
}

/// One message of each variant of [`Page`].
#[cfg(all(test, feature = "catalog"))]
pub(super) const fn samples() -> Vec<Message> {
    Vec::new()
}
