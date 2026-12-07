//! The KDE adapter for the shared code's messages (ADR 0026): turns a finished message into the form the KDE HIG asks
//! of its role, by the role alone. The words, their translation and their values are core's.

use cxx_qt_lib::QString;
use usbguard_gui_core::text::{self, EditQuestion, Message, Role, RowText, Shown, pages::Page};

/// The message, finished and in KDE's form.
pub fn show(message: &Message) -> String {
    adapt(
        &text::show(message),
        |label| {
            text::show(&Message::LabelColon {
                label: label.to_owned(),
            })
            .text
        },
        |label| {
            text::show(&Message::Ellipsis {
                label: label.to_owned(),
            })
            .text
        },
    )
}

/// A page's message made from values, in KDE's form, for a group's bridge (`page_<group>.rs`): a typed call each,
/// which makes the message and hands the QML its text. The messages without values are the properties of `Words`
/// (`words.rs`).
pub fn say_page(page: Page) -> QString {
    QString::from(show(&Message::Page(page)).as_str())
}

/// A line of a row: the device's or the rule's own text as it is, its words in KDE's form.
pub fn row(line: &RowText) -> String {
    line.shown(show)
}

/// The question a lock-out asks before an edit is made anyway, in KDE's form: its title, what it says and the word of
/// its button, as a bridge hands them to its page.
pub fn question(question: &EditQuestion) -> [String; 3] {
    [
        show(&question.title),
        show(&question.text),
        show(&question.confirm),
    ]
}

/// A count from QML, where a negative one is none.
pub fn count(count: i32) -> u64 {
    u64::try_from(count).unwrap_or_default()
}

/// The messages as a list in running text.
pub fn list(items: &[Message]) -> String {
    text::current().list(items)
}

/// KDE's form of a shown message: title capitalization on the untranslated English of a title, a heading, a button or
/// a menu item, its own words only (a name filled in keeps its capitals); the ellipsis after an action that asks for more before it acts (`ellipsis` finishes it); the colon
/// after a form label (`colon` finishes it, so the language decides its spacing); the mnemonic as `&` before its
/// letter, with a literal `&` doubled, in a role that takes one.
fn adapt(
    shown: &Shown,
    colon: impl Fn(&str) -> String,
    ellipsis: impl Fn(&str) -> String,
) -> String {
    let titled = matches!(
        shown.role,
        Role::Title | Role::Heading | Role::Button | Role::MenuItem
    ) && !shown.translated;
    let mut words = if titled {
        shown.title_case()
    } else {
        shown.text.clone()
    };
    let mut mnemonic = shown.mnemonic;
    let mut wrap = |around: &dyn Fn(&str) -> String| {
        let wrapped = around(&words);
        let offset = wrapped.find(&words).map_or(0, |at| {
            wrapped.get(..at).unwrap_or_default().chars().count()
        });
        mnemonic = mnemonic.map(|at| at + offset);
        words = wrapped;
    };
    if shown.asks && matches!(shown.role, Role::Button | Role::MenuItem) {
        wrap(&ellipsis);
    }
    if shown.role == Role::FormLabel {
        wrap(&colon);
    }
    if !shown.role.takes_mnemonic() {
        return words;
    }
    let mut out = String::with_capacity(words.len() + 1);
    for (index, c) in words.chars().enumerate() {
        if Some(index) == mnemonic {
            out.push('&');
        }
        if c == '&' {
            out.push('&');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::adapt;
    use std::ops::Range;
    use usbguard_gui_core::text::{Role, Shown};

    fn shown(text: &str, role: Role, mnemonic: Option<usize>, translated: bool) -> Shown {
        Shown {
            text: text.into(),
            role,
            mnemonic,
            translated,
            asks: false,
            filled: vec![],
        }
    }

    fn ellipsis(label: &str) -> String {
        format!("{label}…")
    }

    fn colon(label: &str) -> String {
        format!("{label} :")
    }

    #[test]
    fn writes_the_mnemonic_as_qt_does() {
        assert_eq!(
            adapt(
                &shown("Save all", Role::Button, Some(5), false),
                colon,
                ellipsis
            ),
            "Save &All"
        );
        assert_eq!(
            adapt(
                &shown("Drag & drop", Role::MenuItem, Some(0), true),
                colon,
                ellipsis
            ),
            "&Drag && drop"
        );
        assert_eq!(
            adapt(
                &shown("Plug & play", Role::Sentence, None, false),
                colon,
                ellipsis
            ),
            "Plug & play"
        );
    }

    #[test]
    fn title_case_only_for_the_untranslated_english_of_its_roles() {
        assert_eq!(
            adapt(
                &shown("allow always", Role::Button, None, false),
                colon,
                ellipsis
            ),
            "Allow Always"
        );
        assert_eq!(
            adapt(
                &shown("save into preset", Role::Title, None, false),
                colon,
                ellipsis
            ),
            "Save into Preset"
        );
        assert_eq!(
            adapt(
                &shown("immer zulassen", Role::Button, None, true),
                colon,
                ellipsis
            ),
            "immer zulassen"
        );
        assert_eq!(
            adapt(
                &shown("only in this port", Role::Option, None, false),
                colon,
                ellipsis
            ),
            "only in this port"
        );
    }

    #[test]
    fn title_case_leaves_a_filled_name_as_it_is() {
        let title = Shown {
            filled: vec![Range { start: 10, end: 19 }],
            ..shown("rules of “home dock”", Role::Title, None, false)
        };
        assert_eq!(adapt(&title, colon, ellipsis), "Rules of “home dock”");
    }

    #[test]
    fn a_form_label_gets_the_languages_colon() {
        assert_eq!(
            adapt(
                &shown("Name", Role::FormLabel, Some(0), false),
                colon,
                ellipsis
            ),
            "&Name :"
        );
        assert_eq!(
            adapt(
                &shown("Nom", Role::FormLabel, Some(1), true),
                |l| format!("« {l} » :"),
                ellipsis
            ),
            "« N&om » :"
        );
    }

    #[test]
    fn an_action_that_asks_gets_the_languages_ellipsis() {
        let asks = |role, mnemonic| Shown {
            asks: true,
            ..shown("Pause", role, mnemonic, false)
        };
        assert_eq!(
            adapt(&asks(Role::MenuItem, Some(0)), colon, ellipsis),
            "&Pause…"
        );
        assert_eq!(
            adapt(&asks(Role::Button, Some(1)), colon, |l| format!("« {l} »")),
            "« P&ause »"
        );
        assert_eq!(adapt(&asks(Role::Sentence, None), colon, ellipsis), "Pause");
    }
}
