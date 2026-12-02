//! Changing what a preset holds, for the active preset (#23): Save into preset and the rule Allow
//! always adds.

use super::{Error, Presets};
use crate::rule;

impl Presets {
    /// Makes a preset's rules the text of a rule file, read as [`Presets::create`] reads it; its id
    /// and name stay.
    ///
    /// # Errors
    /// [`Error::NotFound`] or [`Error::Unwritable`]; nothing is changed then.
    pub fn set_rules(&mut self, id: &str, rules: &str) -> Result<(), Error> {
        let mut preset = self.get(id).cloned().ok_or(Error::NotFound)?;
        preset.rules = rule::Document::parse_marked(rules);
        self.write(&preset)?;
        self.remove_entry(id);
        self.insert(preset);
        Ok(())
    }
}
