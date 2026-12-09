//! The GNOME adapter for the shared code's messages (ADR 0026, ADR 0030): turns a finished message into the form the
//! GNOME HIG asks of its role, by the role alone. The words, their translation and their values are core's.

use usbguard_gui_core::text::pages::{self, Page, app, devices, guide};
use usbguard_gui_core::text::{self, Message, Role, RowText, Shown};

/// The message, finished and in GNOME's form, with its mnemonic as GTK writes it (`_` before the letter), for a widget
/// that reads one (`use-underline`).
pub fn show(message: &Message) -> String {
    adapt(&text::show(message), ellipsis, true)
}

/// The message in GNOME's form without a mnemonic: what the desktop shows outside the window (a notification, its
/// buttons), and a widget that reads no mnemonic.
pub fn plain(message: &Message) -> String {
    adapt(&text::show(message), ellipsis, false)
}

/// A word of the window, the banners and the shared pieces.
pub fn app(fixed: app::Fixed) -> String {
    plain(&Message::Fixed(pages::Fixed::App(fixed)))
}

/// A word of the window with its mnemonic, for a menu item or a dialog's response.
pub fn show_fixed(fixed: app::Fixed) -> String {
    show(&Message::Fixed(pages::Fixed::App(fixed)))
}

/// A word of the first-run and setup pages.
pub fn guide(fixed: guide::Fixed) -> String {
    plain(&Message::Fixed(pages::Fixed::Guide(fixed)))
}

/// A word of the Devices, Rules and Activity pages.
pub fn devices(fixed: devices::Fixed) -> String {
    plain(&Message::Fixed(pages::Fixed::Devices(fixed)))
}

/// A word of the Devices, Rules and Activity pages with its mnemonic, for a button or a dialog's response.
pub fn show_devices(fixed: devices::Fixed) -> String {
    show(&Message::Fixed(pages::Fixed::Devices(fixed)))
}

/// A message of the Devices, Rules and Activity pages made from values.
pub fn devices_page(page: devices::Page) -> String {
    plain(&Message::Page(Page::Devices(page)))
}

/// A tooltip: `hint` and the shortcut `accel` (as `<Control>n`) in the words GTK writes it with, joined as core says.
pub fn with_key(hint: Message, accel: &str) -> String {
    let key = gtk::accelerator_parse(accel).map_or_else(String::new, |(key, mods)| {
        gtk::accelerator_get_label(key, mods).to_string()
    });
    page(Page::App(app::Page::WithKey {
        hint: Box::new(hint),
        key,
    }))
}

/// A line of a row: the device's or the rule's own text as it is, its words in GNOME's form.
pub fn row(line: &RowText) -> String {
    line.shown(plain)
}

/// A page's message made from values.
pub fn page(page: Page) -> String {
    plain(&Message::Page(page))
}

fn ellipsis(label: &str) -> String {
    text::show(&Message::Ellipsis {
        label: label.to_owned(),
    })
    .text
}

/// GNOME's form of a shown message: header capitalization on the untranslated English of a title, a heading, a button
/// or a menu item, its own words only (a name filled in keeps its capitals); the ellipsis after an action that asks for
/// more before it acts (`ellipsis` finishes it, so the language decides its form); and, with `mnemonic`, `_` before the
/// mnemonic's letter and a literal `_` doubled, in a role that takes one. A form label takes no colon: GNOME's rows and
/// fields name themselves.
fn adapt(shown: &Shown, ellipsis: impl Fn(&str) -> String, mnemonic: bool) -> String {
    let titled = matches!(
        shown.role,
        Role::Title | Role::Heading | Role::Button | Role::MenuItem
    ) && !shown.translated;
    let mut words = if titled {
        shown.title_case()
    } else {
        shown.text.clone()
    };
    let mut at = shown.mnemonic;
    if shown.asks && matches!(shown.role, Role::Button | Role::MenuItem) {
        let wrapped = ellipsis(&words);
        let offset = wrapped.find(&words).map_or(0, |found| {
            wrapped.get(..found).unwrap_or_default().chars().count()
        });
        at = at.map(|at| at + offset);
        words = wrapped;
    }
    if !mnemonic || !shown.role.takes_mnemonic() {
        return words;
    }
    let mut out = String::with_capacity(words.len() + 1);
    for (index, c) in words.chars().enumerate() {
        if Some(index) == at {
            out.push('_');
        }
        if c == '_' {
            out.push('_');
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
            asks: false,
            filled: vec![],
        }
    }

    fn ellipsis(label: &str) -> String {
        format!("{label}…")
    }

    #[test]
    fn writes_the_mnemonic_as_gtk_does() {
        assert_eq!(
            adapt(
                &shown("Save all", Role::Button, Some(5), false),
                ellipsis,
                true
            ),
            "Save _All"
        );
        assert_eq!(
            adapt(
                &shown("snake_case", Role::MenuItem, Some(0), true),
                ellipsis,
                true
            ),
            "_snake__case"
        );
        assert_eq!(
            adapt(
                &shown("Save all", Role::Button, Some(5), false),
                ellipsis,
                false
            ),
            "Save All"
        );
        assert_eq!(
            adapt(&shown("a_b", Role::Sentence, None, false), ellipsis, true),
            "a_b"
        );
    }

    #[test]
    fn capitalizes_headers_only_in_english() {
        assert_eq!(
            adapt(
                &shown("allow always", Role::Button, None, false),
                ellipsis,
                true
            ),
            "Allow Always"
        );
        assert_eq!(
            adapt(
                &shown("permitir sempre", Role::Button, None, true),
                ellipsis,
                true
            ),
            "permitir sempre"
        );
        assert_eq!(
            adapt(
                &shown("not connected", Role::Sentence, None, false),
                ellipsis,
                true
            ),
            "not connected"
        );
    }

    #[test]
    fn an_action_that_asks_gets_the_ellipsis_and_keeps_its_mnemonic() {
        let mut asks = shown("Apply rules", Role::Button, Some(0), false);
        asks.asks = true;
        assert_eq!(adapt(&asks, ellipsis, true), "_Apply Rules…");
        assert_eq!(adapt(&asks, |l| format!("« {l}"), true), "« _Apply Rules");
        let mut label = shown("Name", Role::FormLabel, None, false);
        label.asks = true;
        assert_eq!(adapt(&label, ellipsis, true), "Name");
    }
}
