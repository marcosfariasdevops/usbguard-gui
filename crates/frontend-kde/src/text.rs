//! The KDE adapter for the shared code's messages (ADR 0026): turns a finished message into the form the KDE HIG asks
//! of its role, by the role alone. The words, their translation and their values are core's.

use usbguard_gui_core::text::{self, Message, Role, Shown};

/// The message, finished and in KDE's form.
pub fn show(message: &Message) -> String {
    adapt(&text::show(message), |label| {
        text::show(&Message::LabelColon {
            label: label.to_owned(),
        })
        .text
    })
}

/// The messages as a list in running text.
pub fn list(items: &[Message]) -> String {
    text::current().list(items)
}

/// KDE's form of a shown message: title capitalization on the untranslated English of a title, a heading, a button or
/// a menu item; the colon after a form label (`colon` finishes it, so the language decides its spacing); the
/// mnemonic as `&` before its letter, with a literal `&` doubled, in a role that takes one.
fn adapt(shown: &Shown, colon: impl Fn(&str) -> String) -> String {
    let titled = matches!(
        shown.role,
        Role::Title | Role::Heading | Role::Button | Role::MenuItem
    ) && !shown.translated;
    let mut words = if titled {
        text::title_case(&shown.text)
    } else {
        shown.text.clone()
    };
    let mut mnemonic = shown.mnemonic;
    if shown.role == Role::FormLabel {
        let with_colon = colon(&words);
        let offset = with_colon.find(&words).map_or(0, |at| {
            with_colon.get(..at).unwrap_or_default().chars().count()
        });
        mnemonic = mnemonic.map(|at| at + offset);
        words = with_colon;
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
    use usbguard_gui_core::text::{Role, Shown};

    fn shown(text: &str, role: Role, mnemonic: Option<usize>, translated: bool) -> Shown {
        Shown {
            text: text.into(),
            role,
            mnemonic,
            translated,
        }
    }

    fn colon(label: &str) -> String {
        format!("{label} :")
    }

    #[test]
    fn writes_the_mnemonic_as_qt_does() {
        assert_eq!(
            adapt(&shown("Save all", Role::Button, Some(5), false), colon),
            "Save &All"
        );
        assert_eq!(
            adapt(&shown("Drag & drop", Role::MenuItem, Some(0), true), colon),
            "&Drag && drop"
        );
        assert_eq!(
            adapt(&shown("Plug & play", Role::Sentence, None, false), colon),
            "Plug & play"
        );
    }

    #[test]
    fn title_case_only_for_the_untranslated_english_of_its_roles() {
        assert_eq!(
            adapt(&shown("allow always", Role::Button, None, false), colon),
            "Allow Always"
        );
        assert_eq!(
            adapt(&shown("save into preset", Role::Title, None, false), colon),
            "Save into Preset"
        );
        assert_eq!(
            adapt(&shown("immer zulassen", Role::Button, None, true), colon),
            "immer zulassen"
        );
        assert_eq!(
            adapt(
                &shown("only in this port", Role::Option, None, false),
                colon
            ),
            "only in this port"
        );
    }

    #[test]
    fn a_form_label_gets_the_languages_colon() {
        assert_eq!(
            adapt(&shown("Name", Role::FormLabel, Some(0), false), colon),
            "&Name :"
        );
        assert_eq!(
            adapt(&shown("Nom", Role::FormLabel, Some(1), true), |l| format!(
                "« {l} » :"
            )),
            "« N&om » :"
        );
    }
}
