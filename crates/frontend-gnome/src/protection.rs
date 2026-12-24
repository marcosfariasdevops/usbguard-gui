//! The protection state in the window (ADR 0025): the button in the top bar of every page that names the state and
//! changes it, the banner while it is not Protected, and the questions Locked and Paused ask first. The session decides
//! every state and gives the time Paused has left; nothing here counts it down or ends it.

use adw::prelude::*;
use adw::subclass::prelude::*;
use gtk::{gio, glib};
use usbguard_gui_core::protection::{Outcome, PAUSE_DEFAULT, Wanted, pause_choices};
use usbguard_gui_core::text::pages::app;
use usbguard_gui_core::text::{Message, Question};
use usbguard_gui_session::{Asking, ProtectionView, StateIcon};

use crate::session;
use crate::text;
use crate::window::Window;

/// The name of the window's action that asks for a state: the window's own name for it, which nothing shows.
const fn action_name(wanted: Wanted) -> &'static str {
    match wanted {
        Wanted::Protected => "protected",
        Wanted::Locked => "locked",
        Wanted::Paused => "paused",
    }
}

/// The states the user can ask for, each an action of the window named by [`action_name`], and its word.
const CHOICES: [(Wanted, app::Fixed); 3] = [
    (Wanted::Protected, app::Fixed::Protected),
    (Wanted::Locked, app::Fixed::Locked),
    (Wanted::Paused, app::Fixed::Paused),
];

/// The target of each choice's menu item: GTK draws an item as one of a group to choose from when its action has a
/// target, and each choice is an action of its own because each is offered or not.
const CHOSEN: &str = "on";

/// The state of a choice's action.
fn chosen(chosen: bool) -> glib::Variant {
    if chosen { CHOSEN } else { "" }.to_variant()
}

/// The name in the icon theme of the icon that goes with a state's name.
const fn icon(icon: StateIcon) -> &'static str {
    match icon {
        StateIcon::Protected => "security-high-symbolic",
        StateIcon::Locked => "changes-prevent-symbolic",
        StateIcon::Paused => "security-low-symbolic",
        StateIcon::Custom => "security-medium-symbolic",
        StateIcon::Failed => "dialog-error-symbolic",
        StateIcon::NotConnected => "network-offline-symbolic",
    }
}

impl Window {
    /// The state's menu and actions, and the banner's button.
    pub(crate) fn set_up_protection(&self) {
        let imp = self.imp();
        let menu = gio::Menu::new();
        for (wanted, word) in CHOICES {
            let action = gio::SimpleAction::new_stateful(
                action_name(wanted),
                Some(&String::static_variant_type()),
                &chosen(false),
            );
            // why: a handler of its own keeps the check where the session puts it; the state is the session's
            action.connect_activate(glib::clone!(
                #[weak(rename_to = window)]
                self,
                move |_, _| window.choose_state(wanted)
            ));
            self.add_action(&action);
            menu.append(
                Some(&text::show_fixed(word)),
                Some(&format!("win.{}::{CHOSEN}", action_name(wanted))),
            );
        }
        imp.protection_button.set_menu_model(Some(&menu));
        let back = gio::ActionEntry::builder("back-to-protected")
            .activate(|_: &Self, _, _| {
                session::with(|session| session.protect(Wanted::Protected, false));
            })
            .build();
        self.add_action_entries([back]);
        self.show_protection(&ProtectionView::default());
    }

    /// Protected and Locked at once; Paused asks how long first.
    fn choose_state(&self, wanted: Wanted) {
        if wanted == Wanted::Paused {
            self.ask_pause();
        } else {
            session::with(|session| session.protect(wanted, false));
        }
    }

    /// The state as the session last sent it: the button's name, icon and hint, which choices are offered, the
    /// banner. The session says each of them; this only puts them on the widgets.
    pub(crate) fn show_protection(&self, view: &ProtectionView) {
        let imp = self.imp();
        let headline = view.headline(text::plain);
        let name = text::plain(&headline.name);
        imp.protection_icon.set_icon_name(Some(icon(headline.icon)));
        imp.protection_label.set_label(&name);
        imp.protection_button
            .set_tooltip_text(Some(&text::plain(&headline.hint)));
        imp.protection_button
            .update_property(&[gtk::accessible::Property::Label(&name)]);

        for choice in view.choices() {
            let Some(action) = self
                .lookup_action(action_name(choice.wanted))
                .and_downcast::<gio::SimpleAction>()
            else {
                continue;
            };
            action.set_enabled(choice.enabled);
            action.set_state(&chosen(choice.checked));
        }

        let banner = view.banner(text::plain);
        let back = banner.as_ref().is_some_and(|banner| banner.action);
        imp.protection_banner.set_button_label(
            back.then(|| text::app(app::Fixed::BackToProtected))
                .as_deref(),
        );
        imp.protection_banner.set_revealed(banner.is_some());
        imp.protection_banner
            .set_title(&banner.map_or_else(String::new, |banner| text::plain(&banner.words)));
    }

    /// A change of state ended, whoever asked for it: why nothing changed. One that needs confirmation is the
    /// session's question, which follows.
    pub(crate) fn protected(&self, outcome: &Outcome) {
        if let Some(message) = Message::protect_outcome(outcome) {
            // why nothing changed and how it is told are core's
            self.tell(&text::plain(&message), outcome.tone());
        }
    }

    /// The session's question before Locked when it would leave no keyboard or mouse that works.
    pub(crate) fn ask_lock(&self, serial: u64, question: &Question) {
        self.present();
        let imp = self.imp();
        crate::question::close(&imp.locked);
        let window = self.downgrade();
        let open = crate::question::dialog(Asking::Lock, serial, question, move || {
            if let Some(window) = window.upgrade() {
                window.imp().locked.take();
            }
        });
        open.dialog.present(Some(self));
        imp.locked.replace(Some(open));
    }

    /// The session withdrew its question before Locked.
    pub(crate) fn withdraw_lock(&self) {
        crate::question::close(&self.imp().locked);
    }

    /// Asks how long Paused lasts, 15 minutes unless the user picks another, and says what it does.
    fn ask_pause(&self) {
        let dialog = adw::AlertDialog::new(
            Some(&text::app(app::Fixed::PauseTitle)),
            Some(&text::plain(&Message::PauseExplained)),
        );
        let lengths = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .css_classes(["boxed-list"])
            .build();
        let mut first: Option<gtk::CheckButton> = None;
        let mut buttons = Vec::new();
        // the lengths, their words and the one chosen at first are core's
        for choice in pause_choices() {
            let button = gtk::CheckButton::builder()
                .valign(gtk::Align::Center)
                .build();
            button.set_group(first.as_ref());
            button.set_active(choice.default);
            first.get_or_insert_with(|| button.clone());
            let row = adw::ActionRow::builder()
                .title(text::plain(&choice.words()))
                .use_markup(false)
                .activatable_widget(&button)
                .build();
            row.add_prefix(&button);
            lengths.append(&row);
            buttons.push((choice.minutes, button));
        }
        dialog.set_extra_child(Some(&lengths));
        dialog.add_responses(&[
            ("cancel", &text::show_fixed(app::Fixed::Cancel)),
            ("pause", &text::show_fixed(app::Fixed::PauseButton)),
        ]);
        dialog.set_response_appearance("pause", adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some("pause"));
        dialog.set_close_response("cancel");
        dialog.connect_response(Some("pause"), move |_, _| {
            let minutes = buttons
                .iter()
                .find(|(_, button)| button.is_active())
                .map_or(PAUSE_DEFAULT, |(minutes, _)| *minutes);
            session::with(|session| session.pause(minutes));
        });
        dialog.present(Some(self));
    }
}

#[cfg(test)]
impl Window {
    /// The state's name on the button, and what the banner says while it shows.
    pub fn protection_words(&self) -> (String, Option<String>) {
        let imp = self.imp();
        let banner = &imp.protection_banner;
        (
            imp.protection_label.label().to_string(),
            banner.is_revealed().then(|| banner.title().to_string()),
        )
    }

    /// Which of Protected, Locked and Paused are offered, and which is checked.
    pub fn protection_choices(&self) -> Vec<(bool, bool)> {
        CHOICES
            .iter()
            .map(|(wanted, _)| {
                self.lookup_action(action_name(*wanted))
                    .map_or((false, false), |action| {
                        (
                            action.is_enabled(),
                            action.state().is_some_and(|state| state == chosen(true)),
                        )
                    })
            })
            .collect()
    }

    /// Chooses Protected, Locked or Paused, as the menu does.
    pub fn choose_protection(&self, wanted: Wanted) {
        gio::prelude::ActionGroupExt::activate_action(
            self,
            action_name(wanted),
            Some(&chosen(true)),
        );
    }
}
