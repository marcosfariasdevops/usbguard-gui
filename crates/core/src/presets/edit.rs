//! Changing what a preset holds, for the active preset (#23): Save into preset and the rule Allow
//! always adds.

use super::{Error, Presets};
use crate::rule;

impl Presets {
    /// Makes a preset's rules the text of a rule file, read as plain rule text (a `# off: `
    /// comment stays a comment); its id and name stay. For text from `USBGuard`.
    ///
    /// # Errors
    /// [`Error::NotFound`] or [`Error::Unwritable`]; nothing is changed then.
    pub fn set_rules(&mut self, id: &str, rules: &str) -> Result<(), Error> {
        self.set_document(id, rule::Document::parse(rules))
    }

    /// Makes a preset's rules this document, as it is: its disabled rules stay disabled and its
    /// comments stay comments. Its id and name stay.
    ///
    /// # Errors
    /// [`Error::NotFound`] or [`Error::Unwritable`]; nothing is changed then.
    pub fn set_document(&mut self, id: &str, rules: rule::Document) -> Result<(), Error> {
        let mut preset = self.get(id).cloned().ok_or(Error::NotFound)?;
        preset.rules = rules;
        self.write(&preset)?;
        self.remove_entry(id);
        self.insert(preset);
        Ok(())
    }
}
