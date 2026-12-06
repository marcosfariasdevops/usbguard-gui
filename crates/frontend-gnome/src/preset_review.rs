//! The pieces the Presets page and its editors share: the presets group's words in GNOME's form, the rules a change
//! adds, removes and moves, the broad rules, and what the Apply review says. What a change does, which rules are broad
//! and why are core's (`usbguard_gui_core::active::Review`, `Preset::broad_rules`); these only lay them out.

use adw::prelude::*;
use gtk::glib;
use usbguard_gui_core::active::{Diff, Review};
use usbguard_gui_core::rule::{Broad, BroadRule};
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

/// The rules a change adds, removes and moves, under a heading each; a list that is empty is left out.
pub fn changes(diff: &Diff) -> gtk::Box {
    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    for (lines, heading) in [
        (
            &diff.added,
            ps::Page::RulesAdded {
                count: count(diff.added.len()),
            },
        ),
        (
            &diff.removed,
            ps::Page::RulesRemoved {
                count: count(diff.removed.len()),
            },
        ),
        (
            &diff.moved,
            ps::Page::RulesMoved {
                count: count(diff.moved.len()),
            },
        ),
    ] {
        if lines.is_empty() {
            continue;
        }
        let title = wrapped(&page_words(heading));
        title.add_css_class("heading");
        content.append(&title);
        let scrolled = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .max_content_height(160)
            .child(&rule_lines(lines))
            .build();
        content.append(&scrolled);
    }
    content
}

/// Why a rule is broad, in a sentence.
fn reason(kind: Broad) -> String {
    text::app(match kind {
        Broad::Bare => app::Fixed::BroadBare,
        Broad::InterfaceOnly => app::Fixed::BroadInterfaceOnly,
        Broad::NoId => app::Fixed::BroadNoId,
        Broad::Condition => app::Fixed::BroadCondition,
        Broad::Unappliable => app::Fixed::BroadUnappliable,
    })
}

/// The broad rules among some rules, apart from the rest: a warning icon and a heading, `intro` under it, then each
/// rule with why it is broad; `limit` > 0 lists only that many and counts the rest. The warning is the icon and the
/// words, never the colour alone. `None` for no broad rule.
pub fn broad(rules: &[BroadRule], intro: &str, limit: usize) -> Option<gtk::Box> {
    if rules.is_empty() {
        return None;
    }
    let content = gtk::Box::new(gtk::Orientation::Vertical, 6);
    let heading = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let icon = gtk::Image::from_icon_name("dialog-warning-symbolic");
    icon.set_accessible_role(gtk::AccessibleRole::Presentation);
    icon.add_css_class("warning");
    heading.append(&icon);
    let title = wrapped(&text::page(Page::App(app::Page::BroadRules {
        count: count(rules.len()),
    })));
    title.add_css_class("heading");
    heading.append(&title);
    content.append(&heading);
    if !intro.is_empty() {
        content.append(&wrapped(intro));
    }
    let shown = if limit > 0 {
        limit.min(rules.len())
    } else {
        rules.len()
    };
    for rule in rules.iter().take(shown) {
        content.append(&rule_lines(std::slice::from_ref(&rule.rule)));
        if rule.live {
            content.append(&wrapped(&text::app(app::Fixed::BroadInPolicy)));
        }
        let why: Vec<String> = rule.kinds.iter().copied().map(reason).collect();
        let why = wrapped(&why.join(" "));
        why.add_css_class("dimmed");
        content.append(&why);
    }
    if rules.len() > shown {
        content.append(&wrapped(&text::page(Page::App(
            app::Page::BroadRulesMore {
                count: count(rules.len() - shown),
            },
        ))));
    }
    Some(content)
}

/// What the Apply review shows under its intro: the devices that would stop working, those the change leaves as
/// they are, the broad rules, and the rules it adds, removes and moves.
pub fn apply_extra(review: &Review) -> gtk::Box {
    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    if let Some(names) = review.lockout.as_ref().filter(|names| !names.is_empty()) {
        let lockout = wrapped(&text::plain(&Message::LockoutApply {
            names: names.clone(),
        }));
        lockout.add_css_class("error");
        content.append(&lockout);
    }
    let held = &review.held_back;
    for (names, page) in [
        (
            &held.hub,
            ps::Page::HeldHub {
                count: count(held.hub.len()),
                names: held.hub.join("\n"),
            },
        ),
        (
            &held.condition,
            ps::Page::HeldCondition {
                count: count(held.condition.len()),
                names: held.condition.join("\n"),
            },
        ),
        (
            &held.unapplicable,
            ps::Page::HeldUnapplicable {
                count: count(held.unapplicable.len()),
                names: held.unapplicable.join("\n"),
            },
        ),
    ] {
        if !names.is_empty() {
            content.append(&wrapped(&page_words(page)));
        }
    }
    if let Some(broad) = broad(&review.broad, &words(ps::Fixed::BroadBeforeApply), 0) {
        content.append(&broad);
    }
    content.append(&changes(&review.diff));
    if !review.diff.removed.is_empty() {
        let note = wrapped(&words(ps::Fixed::RemovesEverything));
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
pub fn more_button(menu: &gtk::gio::Menu) -> gtk::MenuButton {
    let more = words(ps::Fixed::MoreActions);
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
