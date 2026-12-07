//! The words the user reads, in one gettext catalog translated once (ADR 0026).
//!
//! A frontend names what it shows with a [`Message`], a variant that carries its values, and gets it finished from
//! [`Text::show`]: translated into the languages picked at start-up ([`locale::languages`]), its plural form chosen,
//! its named placeholders filled after translation, and its role and mnemonic reported for the frontend's adapter.
//! The catalog is `<lang>/LC_MESSAGES/usbguard-gui.mo` under [`locale::directories`]; a message it lacks is shown in
//! the English it is written in. Nothing here needs a toolkit. The reader of the catalogs (`locale`, `mo`, `plural`) is
//! the `catalog` feature, which the Helper builds without: it shows no text and links no reader (ADR 0026), and
//! without the feature every message is its English.

#[cfg(feature = "catalog")]
pub mod locale;
mod message;
#[cfg(feature = "catalog")]
pub mod mo;
#[cfg(feature = "catalog")]
pub mod plural;
#[cfg(test)]
mod tests;
mod tone;

pub use tone::Tone;

pub use message::{
    DeviceButton, EditQuestion, Fault, Message, RowText, RulePage, pages, ports as port_text,
};

#[cfg(feature = "catalog")]
use mo::Catalog;
use std::ops::Range;
#[cfg(feature = "catalog")]
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// The gettext domain: the name of the catalog file.
pub const DOMAIN: &str = "usbguard-gui";

/// What a message is on screen, which decides its form in each frontend: the adapter writes the mnemonic, the colon and
/// the capitalization a toolkit's guidelines ask of the role. Read from the first word of the message's context.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// A window or page title (`@title`, `@title:window`).
    Title,
    /// A heading inside a page (`@title:group`, `@title:column`, `@title:tab`).
    Heading,
    /// `@action:button`, `@action`.
    Button,
    /// `@action:inmenu`.
    MenuItem,
    /// The label of a field (`@label:textbox` and the other `@label:` cues).
    FormLabel,
    /// A checkbox or a switch (`@option:check`, `@option:switch`, `@option:radio`).
    Option,
    /// `@info:placeholder`.
    Placeholder,
    /// `@info:tooltip`.
    Tooltip,
    /// `@title:notification`.
    NotificationTitle,
    /// A description, a status, an error, a body, the name of a thing (`@info`, `@label`, `@item` and their cues).
    Sentence,
}

impl Role {
    /// The role a context's first word names; `None` for one it does not (a test holds every message to one).
    #[must_use]
    pub fn of_context(context: &str) -> Option<Self> {
        let tag = context.split_whitespace().next().unwrap_or_default();
        let (kind, cue) = tag.split_once(':').map_or((tag, ""), |(k, c)| (k, c));
        Some(match (kind, cue) {
            ("@title", "" | "window") => Self::Title,
            ("@title", "group" | "column" | "tab") => Self::Heading,
            ("@title", "notification") => Self::NotificationTitle,
            ("@action", "" | "button") => Self::Button,
            ("@action", "inmenu") => Self::MenuItem,
            ("@label", "") | ("@info" | "@item", _) => match (kind, cue) {
                ("@info", "placeholder") => Self::Placeholder,
                ("@info", "tooltip") => Self::Tooltip,
                _ => Self::Sentence,
            },
            ("@label", _) => Self::FormLabel,
            ("@option", "check" | "switch" | "radio") => Self::Option,
            _ => return None,
        })
    }

    /// Whether a message of this role marks a mnemonic with `_`; in any other role `_` is a plain character.
    #[must_use]
    pub const fn takes_mnemonic(self) -> bool {
        matches!(
            self,
            Self::Button | Self::MenuItem | Self::FormLabel | Self::Option
        )
    }
}

/// A message, finished: the text to show as plain text, its role, and where its mnemonic is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    /// With its placeholders filled and the mnemonic mark taken out.
    pub text: String,
    pub role: Role,
    /// The index, in characters of `text`, of the letter the mnemonic is on.
    pub mnemonic: Option<usize>,
    /// Whether a catalog gave it; untranslated, it is the English it is written in, the only text the adapter may
    /// change the capitalization of.
    pub translated: bool,
    /// Whether it names an action that asks for more before it acts, which an adapter marks with the language's
    /// ellipsis ([`Message::Ellipsis`]) where its guidelines put one.
    pub asks: bool,
    /// Where, in characters of `text`, the plain values that filled its placeholders are (a name, a count, a detail):
    /// not the message's own words, so [`Shown::title_case`] leaves them as they are.
    pub filled: Vec<Range<usize>>,
}

impl Shown {
    /// The text in English title capitalization ([`title_case`]) for its own words only: a word that holds a filled
    /// value (a preset's or a device's name) keeps the capitals it has.
    #[must_use]
    pub fn title_case(&self) -> String {
        title_case_except(&self.text, &self.filled)
    }
}

/// A message's words as the code writes them, before translation: what [`tr`] and [`trn`] make, and what
/// `scripts/i18n/extract.sh` reads from the source as `msgctxt`, `msgid` and `msgid_plural`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub context: &'static str,
    pub id: &'static str,
    /// The plural id and the count that picks the form.
    pub plural: Option<(&'static str, u64)>,
    /// The values of the placeholders, by name.
    pub values: Vec<(&'static str, Value)>,
    /// Whether it names an action that asks for more before it acts ([`Entry::asks`]).
    pub asks: bool,
}

/// What fills a placeholder: text inserted as it is, or another message (or a list of them) finished in the same
/// language first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    Plain(String),
    Message(Box<Message>),
    List(Vec<Message>),
}

impl From<String> for Value {
    fn from(value: String) -> Self {
        Self::Plain(value)
    }
}

impl From<&str> for Value {
    fn from(value: &str) -> Self {
        Self::Plain(value.to_owned())
    }
}

impl From<Message> for Value {
    fn from(message: Message) -> Self {
        Self::Message(Box::new(message))
    }
}

/// A message without a plural. The context is the role and what the words stand for.
#[must_use]
pub const fn tr(context: &'static str, id: &'static str) -> Entry {
    Entry {
        context,
        id,
        plural: None,
        values: Vec::new(),
        asks: false,
    }
}

/// A message with a plural form picked by `count`, which also fills `{count}`.
#[must_use]
pub fn trn(
    context: &'static str,
    singular: &'static str,
    plural: &'static str,
    count: u64,
) -> Entry {
    Entry {
        context,
        id: singular,
        plural: Some((plural, count)),
        values: vec![("count", Value::Plain(count.to_string()))],
        asks: false,
    }
}

impl Entry {
    /// Marks an action that asks for more (a dialog, a choice) before it acts: the adapter adds the ellipsis, so the
    /// words carry none.
    #[must_use]
    pub const fn asks(mut self) -> Self {
        self.asks = true;
        self
    }

    /// Fills the placeholder `{name}` with `value`, inserted as it is.
    #[must_use]
    pub fn with(mut self, name: &'static str, value: impl Into<Value>) -> Self {
        self.values.push((name, value.into()));
        self
    }

    /// The names of the placeholders its English uses, in both forms.
    #[cfg(feature = "catalog")]
    fn names(&self) -> Vec<String> {
        let mut names = placeholders(self.id);
        for name in self
            .plural
            .map_or_else(Vec::new, |(other, _)| placeholders(other))
        {
            if !names.contains(&name) {
                names.push(name);
            }
        }
        names
    }

    /// Whether a translation can stand for it: it uses only the message's placeholders and keeps each of them (a
    /// plural form may leave out `{count}`), and keeps the mnemonic where the English has one.
    #[cfg(feature = "catalog")]
    fn fits(&self, translation: &str, role: Role) -> bool {
        let names = self.names();
        let used = placeholders(translation);
        let kept = names
            .iter()
            .all(|name| used.contains(name) || (self.plural.is_some() && name == "count"));
        let mnemonic = !role.takes_mnemonic()
            || render(self.id, &[], true).1.is_none()
            || render(translation, &[], true).1.is_some();
        kept && used.iter().all(|name| names.contains(name)) && mnemonic
    }
}

/// The names in a message's placeholders, in order, each once. `{{` and `}}` are literal braces.
#[must_use]
pub fn placeholders(text: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find(['{', '}']) {
        let (_, tail) = rest.split_at(at);
        if tail.starts_with("{{") || tail.starts_with("}}") {
            rest = tail.get(2..).unwrap_or_default();
        } else if let Some(stripped) = tail.strip_prefix('{')
            && let Some(end) = stripped.find('}')
            && let Some(name) = stripped.get(..end)
            && !name.is_empty()
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        {
            if !names.iter().any(|n| n == name) {
                names.push(name.to_owned());
            }
            rest = stripped.get(end + 1..).unwrap_or_default();
        } else {
            rest = tail.get(1..).unwrap_or_default();
        }
    }
    names
}

/// A placeholder's value, finished: its text, and whether it is plain (a name, a count) rather than words of the
/// catalog.
type Filled = (&'static str, String, bool);

/// Fills the placeholders of `template` and, where `mnemonic` is set, takes out the mark: `_` before a letter marks
/// it and `__` is a literal `_`. A value is inserted as it is and never read again. Gives the text, the index, in
/// characters, of the mnemonic's letter, and where the plain values went.
fn render(
    template: &str,
    values: &[Filled],
    mnemonic: bool,
) -> (String, Option<usize>, Vec<Range<usize>>) {
    let mut out = String::with_capacity(template.len());
    let mut chars = 0;
    let mut at = None;
    let mut filled = Vec::new();
    let mut rest = template;
    while let Some(c) = rest.chars().next() {
        let tail = rest.get(c.len_utf8()..).unwrap_or_default();
        let next = tail.chars().next();
        let (piece, skip): (Option<&str>, usize) = match (c, next) {
            ('{', Some('{')) => (Some("{"), 2),
            ('}', Some('}')) => (Some("}"), 2),
            ('_', Some('_')) if mnemonic => (Some("_"), 2),
            ('_', Some(letter)) if mnemonic && at.is_none() && letter.is_alphanumeric() => {
                at = Some(chars);
                (None, 1)
            }
            ('{', _) => {
                let value = tail.find('}').and_then(|end| {
                    let name = tail.get(..end)?;
                    let (_, value, plain) = values.iter().find(|(n, _, _)| *n == name)?;
                    Some((value.as_str(), *plain, end + 2))
                });
                match value {
                    Some((value, plain, len)) => {
                        if plain {
                            filled.push(chars..chars + value.chars().count());
                        }
                        (Some(value), len)
                    }
                    None => (Some("{"), 1),
                }
            }
            _ => (None, 0),
        };
        match (piece, skip) {
            (Some(piece), skip) => {
                out.push_str(piece);
                chars += piece.chars().count();
                rest = advance(rest, skip);
            }
            (None, 1) => rest = tail,
            (None, _) => {
                out.push(c);
                chars += 1;
                rest = tail;
            }
        }
    }
    (out, at, filled)
}

/// `text` without its first `bytes` bytes when that is a character boundary, which the callers guarantee.
fn advance(text: &str, bytes: usize) -> &str {
    text.get(bytes..).unwrap_or_default()
}

/// The translations of the languages picked at start-up, best first.
#[derive(Debug, Default)]
pub struct Text {
    languages: Vec<String>,
    #[cfg(feature = "catalog")]
    catalogs: Vec<Catalog>,
}

impl Text {
    /// No catalog: every message in the English it is written in.
    #[must_use]
    pub fn english() -> Self {
        Self::default()
    }

    /// The catalog of each of `languages` that has one, from the first of `directories` that holds it. A catalog that
    /// cannot be read is logged and skipped.
    #[cfg(feature = "catalog")]
    #[must_use]
    pub fn load(languages: Vec<String>, directories: &[PathBuf]) -> Self {
        let catalogs = languages
            .iter()
            .filter_map(|language| {
                directories.iter().find_map(|dir| {
                    read(
                        &dir.join(language)
                            .join("LC_MESSAGES")
                            .join(format!("{DOMAIN}.mo")),
                    )
                })
            })
            .collect();
        Self {
            languages,
            catalogs,
        }
    }

    /// The languages picked, best first; empty for the English the messages are written in. A toolkit that translates
    /// text of its own is handed the same list, so a window is in one language.
    #[must_use]
    pub fn languages(&self) -> &[String] {
        &self.languages
    }

    /// The message, finished.
    #[must_use]
    pub fn show(&self, message: &Message) -> Shown {
        self.finish(&message.entry())
    }

    /// The messages as a list in running text, each finished, with the language's separator between them.
    #[must_use]
    pub fn list(&self, items: &[Message]) -> String {
        let separator = self.show(&Message::ListSeparator).text;
        items
            .iter()
            .map(|item| self.show(item).text)
            .collect::<Vec<_>>()
            .join(&separator)
    }

    /// The value finished, and whether it is plain rather than words of the catalog.
    fn value(&self, value: &Value) -> (String, bool) {
        match value {
            Value::Plain(text) => (text.clone(), true),
            Value::Message(message) => (self.show(message).text, false),
            Value::List(items) => (self.list(items), false),
        }
    }

    /// The first catalog's translation of the entry that can stand for it.
    #[cfg(feature = "catalog")]
    fn translation(&self, entry: &Entry, role: Role) -> Option<&str> {
        self.catalogs.iter().find_map(|catalog| {
            catalog
                .get(entry.context, entry.id, entry.plural.map(|(_, n)| n))
                .filter(|t| entry.fits(t, role))
        })
    }

    // why: without the reader there is no catalog, and the signature is the reader's
    #[cfg(not(feature = "catalog"))]
    #[expect(
        clippy::unused_self,
        reason = "without the reader there is no catalog to read"
    )]
    const fn translation(&self, _entry: &Entry, _role: Role) -> Option<&str> {
        None
    }

    fn finish(&self, entry: &Entry) -> Shown {
        let role = Role::of_context(entry.context).unwrap_or(Role::Sentence);
        let translation = self.translation(entry, role);
        let english = match entry.plural {
            Some((other, n)) if n != 1 => other,
            _ => entry.id,
        };
        let values: Vec<Filled> = entry
            .values
            .iter()
            .map(|(name, value)| {
                let (text, plain) = self.value(value);
                (*name, text, plain)
            })
            .collect();
        let (text, mnemonic, filled) = render(
            translation.unwrap_or(english),
            &values,
            role.takes_mnemonic(),
        );
        Shown {
            text,
            role,
            mnemonic,
            translated: translation.is_some(),
            asks: entry.asks,
            filled,
        }
    }
}

#[cfg(feature = "catalog")]
fn read(path: &Path) -> Option<Catalog> {
    use std::io::Read;
    let file = std::fs::File::open(path).ok()?;
    let mut bytes = Vec::new();
    if let Err(error) = file.take(mo::MAX_BYTES + 1).read_to_end(&mut bytes) {
        log::warn!("{}: not read: {error}", path.display());
        return None;
    }
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > mo::MAX_BYTES {
        log::warn!("{}: not read: over {} bytes", path.display(), mo::MAX_BYTES);
        return None;
    }
    Catalog::parse(&bytes)
        .inspect_err(|error| log::warn!("{}: not read: {error:?}", path.display()))
        .ok()
}

/// The text of the process: the languages and catalogs picked from the environment the first time it is asked for,
/// which a frontend does at start-up. The language does not change while the app runs.
pub fn current() -> &'static Text {
    static CURRENT: OnceLock<Text> = OnceLock::new();
    CURRENT.get_or_init(from_environment)
}

#[cfg(feature = "catalog")]
fn from_environment() -> Text {
    let env = |name: &str| std::env::var(name).ok();
    let text = Text::load(locale::languages(env), &locale::directories(env));
    log::info!(
        "languages: {:?}, {} catalogs",
        text.languages,
        text.catalogs.len()
    );
    text
}

#[cfg(not(feature = "catalog"))]
fn from_environment() -> Text {
    Text::english()
}

/// The message, finished in the text of the process.
#[must_use]
pub fn show(message: &Message) -> Shown {
    current().show(message)
}

/// Words that stay lower case in a title, unless first or last.
const MINOR_WORDS: [&str; 17] = [
    "a", "an", "and", "as", "at", "but", "by", "for", "from", "in", "into", "nor", "of", "on",
    "or", "the", "to",
];

/// English title capitalization, for an adapter whose guidelines ask it of a role, and only for text that is not
/// translated: every word capitalized except the short ones in the middle. A word with a capital or a digit already
/// (`USBGuard`, `USB`) is left as it is. For a shown message, [`Shown::title_case`], which leaves its values alone.
#[must_use]
pub fn title_case(text: &str) -> String {
    title_case_except(text, &[])
}

/// [`title_case`], leaving every word that overlaps one of `keep` (ranges in characters) as it is.
fn title_case_except(text: &str, keep: &[Range<usize>]) -> String {
    let words: Vec<&str> = text.split(' ').collect();
    let last = words.len().saturating_sub(1);
    let mut start = 0;
    words
        .iter()
        .enumerate()
        .map(|(index, word)| {
            let span = start..start + word.chars().count();
            start = span.end + 1;
            let kept = keep
                .iter()
                .any(|value| value.start < span.end && span.start < value.end);
            let minor = kept || (index != 0 && index != last && MINOR_WORDS.contains(word));
            let mut chars = word.chars();
            match chars.next() {
                Some(first)
                    if !minor && !word.chars().any(|c| c.is_uppercase() || c.is_ascii_digit()) =>
                {
                    first.to_uppercase().chain(chars).collect()
                }
                _ => (*word).to_owned(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}
