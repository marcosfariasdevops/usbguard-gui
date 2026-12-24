//! The pieces the Presets page and its editors share: the presets group's words in GNOME's form, the rules a change
//! adds, removes and moves, the broad rules, and what the Apply review says. What a change does, which rules are broad
//! and why are core's (`usbguard_gui_core::active::Review`, `Preset::broad_rules`); these only lay them out.

use adw::prelude::*;
use gtk::glib;
use usbguard_gui_core::active::{BroadLines, ChangeList, Review};
use usbguard_gui_core::text::Message;
use usbguard_gui_core::text::pages::{self, Page, app, presets as ps};

use crate::text;

/// A word of the Presets page and its editors.
pub fn words(fixed: ps::Fixed) -> String {
    text::plain(&Message::Fixed(pages::Fixed::Presets(fixed)))
}

/// A word with its mnemonic, for a button, a menu item or a dialog's response.
pub fn show_words(fixed: ps::Fixed) -> String {
    text::show(&Message::Fixed(pages::Fixed::Presets(fixed)))
}

/// A message of the Presets page and its editors made from values.
pub fn page_words(page: ps::Page) -> String {
    text::page(Page::Presets(page))
}

/// A count as the number that picks a plural form.
pub fn count(value: usize) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}

/// A label that wraps, read from the start.
pub fn wrapped(words: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(words)
        .wrap(true)
        .xalign(0.0)
        .build()
}

/// Rules, one per line, in the rule language's monospace, which can be selected and copied.
fn rule_lines(lines: &[String]) -> gtk::Label {
    let label = gtk::Label::builder()
        .label(lines.join("\n"))
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::Char)
        .selectable(true)
        .xalign(0.0)
        .build();
    label.add_css_class("monospace");
    label
}

/// The rules a change adds, removes and moves, under a heading each, as core lists them.
pub fn changes(lists: &[ChangeList]) -> gtk::Box {
    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    for list in lists {
        let title = wrapped(&text::plain(&list.heading));
        title.add_css_class("heading");
        content.append(&title);
        let scrolled = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .max_content_height(160)
            .child(&rule_lines(&list.rules))
            .build();
        content.append(&scrolled);
    }
    content
}

/// The broad rules, apart from the rest: a warning icon and a heading, the intro under it, then each rule with why it
/// is broad and, when the list was cut short, how many are not listed. The warning is the icon and the words, never
/// the colour alone.
pub fn broad(lines: &BroadLines) -> gtk::Box {
    let content = gtk::Box::new(gtk::Orientation::Vertical, 6);
    let heading = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let icon = gtk::Image::from_icon_name("dialog-warning-symbolic");
    icon.set_accessible_role(gtk::AccessibleRole::Presentation);
    icon.add_css_class("warning");
    heading.append(&icon);
    let title = wrapped(&text::plain(&lines.heading));
    title.add_css_class("heading");
    heading.append(&title);
    content.append(&heading);
    content.append(&wrapped(&text::plain(&lines.intro)));
    for rule in &lines.rules {
        content.append(&rule_lines(std::slice::from_ref(&rule.rule)));
        if let Some(in_policy) = &rule.in_policy {
            content.append(&wrapped(&text::plain(in_policy)));
        }
        let why = wrapped(&text::plain(&rule.why));
        why.add_css_class("dimmed");
        content.append(&why);
    }
    if let Some(more) = &lines.more {
        content.append(&wrapped(&text::plain(more)));
    }
    content
}

/// What the Apply review shows under its intro, as core lines it up: the devices that would stop working, those the
/// change leaves as they are, the broad rules, and the rules it adds, removes and moves.
pub fn apply_extra(review: &Review) -> gtk::Box {
    let lines = review.lines();
    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    if let Some(warning) = &lines.lockout {
        let lockout = wrapped(&text::plain(warning));
        lockout.add_css_class("error");
        content.append(&lockout);
    }
    for held in &lines.held {
        content.append(&wrapped(&text::plain(held)));
    }
    if let Some(lines) = &lines.broad {
        content.append(&broad(lines));
    }
    content.append(&changes(&lines.changes));
    if let Some(note) = &lines.removes_everything {
        let note = wrapped(&text::plain(note));
        note.add_css_class("dimmed");
        content.append(&note);
    }
    content
}

/// An alert with Cancel and one more response, `id`, worded `label`; the default and the close response are Cancel
/// unless `suggested`, when the response is the default.
pub fn alert(
    heading: &str,
    body: Option<&str>,
    id: &str,
    label: &str,
    suggested: bool,
) -> adw::AlertDialog {
    let dialog = adw::AlertDialog::new(Some(heading), body);
    dialog.add_responses(&[
        ("cancel", &text::show_fixed(app::Fixed::Cancel)),
        (id, label),
    ]);
    if suggested {
        dialog.set_response_appearance(id, adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some(id));
    } else {
        dialog.set_response_appearance(id, adw::ResponseAppearance::Destructive);
        dialog.set_default_response(Some("cancel"));
    }
    dialog.set_close_response("cancel");
    dialog
}

/// A scrolled area for a dialog's extra child, so a long review does not grow past the screen.
pub fn scrolled(child: &impl IsA<gtk::Widget>) -> gtk::ScrolledWindow {
    gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .propagate_natural_height(true)
        .max_content_height(420)
        .child(child)
        .build()
}

/// The words of a menu button that opens the other actions, as its tooltip and its name.
/// The name of the button that opens the menu of a row's other actions.
pub fn more_words() -> String {
    words(ps::Fixed::MoreActions)
}

pub fn more_button(menu: &gtk::gio::Menu) -> gtk::MenuButton {
    let more = more_words();
    let button = gtk::MenuButton::builder()
        .icon_name("view-more-symbolic")
        .valign(gtk::Align::Center)
        .menu_model(menu)
        .tooltip_text(more.as_str())
        .build();
    button.add_css_class("flat");
    button.update_property(&[gtk::accessible::Property::Label(&more)]);
    button
}

/// Escapes `words` for a widget that reads markup.
pub fn escaped(words: &str) -> String {
    glib::markup_escape_text(words).to_string()
}

/// `view` inside `frame` with the example rule over it while it is empty, as the KDE text area shows it: a
/// `GtkTextView` has no placeholder of its own. The label takes no input and the view keeps the focus and the
/// accessible name; the example is its description.
pub fn with_placeholder(view: &gtk::TextView, frame: &impl IsA<gtk::Widget>) -> gtk::Overlay {
    let example = words(ps::Fixed::RulesPlaceholder);
    let label = gtk::Label::builder()
        .label(&example)
        .xalign(0.0)
        .yalign(0.0)
        .halign(gtk::Align::Start)
        .valign(gtk::Align::Start)
        .margin_top(view.top_margin())
        .margin_start(view.left_margin())
        .can_target(false)
        .css_classes(["dimmed", "monospace"])
        .build();
    label.set_accessible_role(gtk::AccessibleRole::Presentation);
    // the example is the view's description only while it shows
    let show = {
        let (label, view) = (label.clone(), view.clone());
        move |empty: bool| {
            label.set_visible(empty);
            if empty {
                view.update_property(&[gtk::accessible::Property::Description(&example)]);
            } else {
                view.reset_property(gtk::AccessibleProperty::Description);
            }
        }
    };
    let buffer = view.buffer();
    show(buffer.char_count() == 0);
    buffer.connect_changed(move |buffer| show(buffer.char_count() == 0));
    let overlay = gtk::Overlay::new();
    overlay.set_child(Some(frame));
    overlay.add_overlay(&label);
    overlay
}
