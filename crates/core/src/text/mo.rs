//! A reader of gettext's compiled catalogs (`.mo`), as `msgfmt` writes them.

use super::plural::{self, Plural};
use std::collections::HashMap;

/// What separates a message's context from its id in a `.mo` key.
const CONTEXT_END: char = '\u{4}';
/// The largest catalog read: the app's whole catalog is far smaller, and a bound keeps a stray file from being read.
pub const MAX_BYTES: u64 = 16 * 1024 * 1024;

/// One language's translations.
#[derive(Debug)]
pub struct Catalog {
    /// By `context\u{4}id` (the singular id for a plural message): the translation, or each plural form.
    entries: HashMap<String, Vec<String>>,
    plural: Plural,
    forms: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// Not a `.mo` file, or one whose tables point outside it.
    Malformed,
    /// Its header names a character set other than UTF-8.
    NotUtf8,
}

impl Catalog {
    /// Reads a catalog from the bytes of a `.mo` file. An entry that is not UTF-8 is left out.
    ///
    /// # Errors
    /// [`Error::Malformed`] when the bytes are not a `.mo` file, [`Error::NotUtf8`] when its charset is another.
    pub fn parse(bytes: &[u8]) -> Result<Self, Error> {
        let word = |at: usize, big: bool| -> Result<usize, Error> {
            let raw: [u8; 4] = bytes
                .get(at..at + 4)
                .and_then(|b| b.try_into().ok())
                .ok_or(Error::Malformed)?;
            let value = if big {
                u32::from_be_bytes(raw)
            } else {
                u32::from_le_bytes(raw)
            };
            usize::try_from(value).map_err(|_| Error::Malformed)
        };
        let big = match word(0, false)? {
            0x9504_12de => false,
            0xde12_0495 => true,
            _ => return Err(Error::Malformed),
        };
        // why: revision 0 and 1 have the same tables; a major revision above 1 is a format this reader does not know
        if word(4, big)? >> 16 > 1 {
            return Err(Error::Malformed);
        }
        let count = word(8, big)?;
        let (originals, translations) = (word(12, big)?, word(16, big)?);
        let string = |table: usize, index: usize| -> Result<&[u8], Error> {
            let at = table
                .checked_add(index.checked_mul(8).ok_or(Error::Malformed)?)
                .ok_or(Error::Malformed)?;
            let (len, offset) = (word(at, big)?, word(at + 4, big)?);
            bytes
                .get(offset..offset.checked_add(len).ok_or(Error::Malformed)?)
                .ok_or(Error::Malformed)
        };
        let mut entries = HashMap::with_capacity(count.min(bytes.len() / 16));
        let mut header = None;
        for index in 0..count {
            let (Ok(original), Ok(translation)) = (
                std::str::from_utf8(string(originals, index)?),
                std::str::from_utf8(string(translations, index)?),
            ) else {
                continue;
            };
            if original.is_empty() {
                header = Some(translation.to_owned());
                continue;
            }
            // why: a plural message's key is its singular and its plural, NUL between; it is found by the singular
            let key = original.split('\0').next().unwrap_or_default().to_owned();
            entries.insert(key, translation.split('\0').map(str::to_owned).collect());
        }
        let header = header.unwrap_or_default();
        let field = |name: &str| {
            header.lines().find_map(|line| {
                let (key, value) = line.split_once(':')?;
                key.trim()
                    .eq_ignore_ascii_case(name)
                    .then(|| value.trim().to_owned())
            })
        };
        if let Some(kind) = field("Content-Type")
            && let Some((_, charset)) = kind.split_once("charset=")
            && !is_utf8(charset)
        {
            return Err(Error::NotUtf8);
        }
        let (forms, plural) = field("Plural-Forms")
            .as_deref()
            .and_then(plural::forms)
            .unwrap_or_else(|| (2, Plural::english()));
        Ok(Self {
            entries,
            plural,
            forms,
        })
    }

    /// The translation of a message, or of its form for `count` when it has a plural; `None` when the catalog has
    /// none or an empty one.
    #[must_use]
    pub fn get(&self, context: &str, id: &str, count: Option<u64>) -> Option<&str> {
        let forms = self.entries.get(&format!("{context}{CONTEXT_END}{id}"))?;
        let index = count.map_or(0, |n| self.plural.eval(n).min(self.forms - 1));
        forms
            .get(usize::try_from(index).ok()?)
            .map(String::as_str)
            .filter(|text| !text.is_empty())
    }
}

/// Whether a charset name is UTF-8, however it is spelt: `UTF-8`, `utf8`, `UTF_8`.
fn is_utf8(charset: &str) -> bool {
    charset
        .trim()
        .chars()
        .filter(|c| !matches!(c, '-' | '_'))
        .collect::<String>()
        .eq_ignore_ascii_case("utf8")
}

/// Builds the bytes of a `.mo` file, as `msgfmt` would, for tests: each entry is the context, the id, the plural
/// id (empty for none) and the translations.
#[cfg(test)]
#[must_use]
pub fn build(header: &str, entries: &[(&str, &str, &str, &[&str])]) -> Vec<u8> {
    let mut pairs: Vec<(String, String)> = vec![(String::new(), header.to_owned())];
    for (context, id, plural, forms) in entries {
        let mut original = format!("{context}{CONTEXT_END}{id}");
        if !plural.is_empty() {
            original = format!("{original}\0{plural}");
        }
        pairs.push((original, forms.join("\0")));
    }
    pairs.sort();
    let count = pairs.len();
    let tables = 28;
    let mut strings = tables + count * 16;
    let mut head = Vec::new();
    let mut originals = Vec::new();
    let mut translations = Vec::new();
    let mut body = Vec::new();
    for (table, pick) in [(&mut originals, 0), (&mut translations, 1)] {
        for pair in &pairs {
            let text = if pick == 0 { &pair.0 } else { &pair.1 };
            for value in [text.len(), strings] {
                table.extend_from_slice(&u32::try_from(value).unwrap_or(u32::MAX).to_le_bytes());
            }
            body.extend_from_slice(text.as_bytes());
            body.push(0);
            strings += text.len() + 1;
        }
    }
    for value in [0x9504_12de, 0, count, tables, tables + count * 8, 0, 0] {
        head.extend_from_slice(&u32::try_from(value).unwrap_or(u32::MAX).to_le_bytes());
    }
    [head, originals, translations, body].concat()
}

#[cfg(test)]
mod tests {
    use super::{Catalog, Error, build};

    const HEADER: &str = "Content-Type: text/plain; charset=UTF-8\nPlural-Forms: nplurals=3; plural=(n==1 ? 0 : n%10>=2 && n%10<=4 && (n%100<10 || n%100>=20) ? 1 : 2);\n";

    #[test]
    fn finds_messages_by_context_and_plural_form() {
        let bytes = build(
            HEADER,
            &[
                ("@action:button", "Block", "", &["Zablokuj"]),
                ("@info rule target", "Block", "", &["Blokuj"]),
                (
                    "@info",
                    "{count} rule",
                    "{count} rules",
                    &["{count} reguła", "{count} reguły", "{count} reguł"],
                ),
                ("@info", "Empty", "", &[""]),
            ],
        );
        let catalog = Catalog::parse(&bytes).expect("a catalog");
        assert_eq!(
            catalog.get("@action:button", "Block", None),
            Some("Zablokuj")
        );
        assert_eq!(
            catalog.get("@info rule target", "Block", None),
            Some("Blokuj")
        );
        assert_eq!(catalog.get("@info", "Block", None), None);
        assert_eq!(
            catalog.get("@info", "{count} rule", Some(1)),
            Some("{count} reguła")
        );
        assert_eq!(
            catalog.get("@info", "{count} rule", Some(3)),
            Some("{count} reguły")
        );
        assert_eq!(
            catalog.get("@info", "{count} rule", Some(5)),
            Some("{count} reguł")
        );
        assert_eq!(catalog.get("@info", "Empty", None), None);
    }

    #[test]
    fn reads_big_endian_files() {
        let mut bytes = build(HEADER, &[("@info", "Yes", "", &["Tak"])]);
        for word in bytes
            .get_mut(..28)
            .into_iter()
            .flat_map(|head| head.as_chunks_mut::<4>().0)
        {
            word.reverse();
        }
        let tables = 28;
        let entries = 2 * 2 * 2;
        for word in bytes
            .get_mut(tables..tables + entries * 4)
            .into_iter()
            .flat_map(|t| t.as_chunks_mut::<4>().0)
        {
            word.reverse();
        }
        let catalog = Catalog::parse(&bytes).expect("a catalog");
        assert_eq!(catalog.get("@info", "Yes", None), Some("Tak"));
    }

    #[test]
    fn a_missing_plural_rule_is_english() {
        let bytes = build(
            "Content-Type: text/plain; charset=UTF-8\n",
            &[("c", "{count} file", "{count} files", &["one", "many"])],
        );
        let catalog = Catalog::parse(&bytes).expect("a catalog");
        assert_eq!(catalog.get("c", "{count} file", Some(1)), Some("one"));
        assert_eq!(catalog.get("c", "{count} file", Some(0)), Some("many"));
    }

    #[test]
    fn reads_utf8_however_the_header_spells_it() {
        for charset in ["UTF-8", "utf-8", "utf8", "UTF8", "utf_8", " Utf-8 "] {
            let bytes = build(
                &format!("Content-Type: text/plain; charset={charset}\n"),
                &[("@info", "Yes", "", &["Tak"])],
            );
            let catalog = Catalog::parse(&bytes).expect("a catalog");
            assert_eq!(
                catalog.get("@info", "Yes", None),
                Some("Tak"),
                "{charset:?}"
            );
        }
    }

    #[test]
    fn refuses_what_is_not_a_utf8_catalog() {
        assert_eq!(Catalog::parse(b"").err(), Some(Error::Malformed));
        assert_eq!(Catalog::parse(&[0u8; 28]).err(), Some(Error::Malformed));
        let latin = build("Content-Type: text/plain; charset=ISO-8859-1\n", &[]);
        assert_eq!(Catalog::parse(&latin).err(), Some(Error::NotUtf8));
        let other = build("Content-Type: text/plain; charset=UTF-16\n", &[]);
        assert_eq!(Catalog::parse(&other).err(), Some(Error::NotUtf8));
        let mut cut = build(HEADER, &[("c", "a", "", &["b"])]);
        cut.truncate(cut.len() - 3);
        assert_eq!(Catalog::parse(&cut).err(), Some(Error::Malformed));
        let mut future = build(HEADER, &[]);
        if let Some(revision) = future.get_mut(6) {
            *revision = 2;
        }
        assert_eq!(Catalog::parse(&future).err(), Some(Error::Malformed));
    }
}
