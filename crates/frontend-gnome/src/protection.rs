//! The protection state in the window (ADR 0025): the button at the foot of the sidebar that names the state and
//! changes it, the banner while it is not Protected, and the questions Locked and Paused ask first. The session decides
//! every state and gives the time Paused has left; nothing here counts it down or ends it.

use adw::prelude::*;
use adw::subclass::prelude::*;
use gtk::{gio, glib};
use usbguard_gui_core::protection::{Outcome, PAUSE_CHOICES, PAUSE_DEFAULT, Wanted};
use usbguard_gui_core::text::Message;
use usbguard_gui_core::text::pages::{Page, app};
use usbguard_gui_session::{Error, ProtectionView, StateIcon};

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

/// The lengths Paused offers, in minutes, and their words.
const LENGTHS: [(u64, app::Fixed); 3] = [
    (PAUSE_CHOICES[0], app::Fixed::PauseFive),
    (PAUSE_CHOICES[1], app::Fixed::PauseQuarter),
    (PAUSE_CHOICES[2], app::Fixed::PauseHour),
];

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
            let action =
                gio::SimpleAction::new_stateful(action_name(wanted), None, &false.to_variant());
            // why: a handler of its own keeps the check where the session puts it; the state is the session's
            action.connect_activate(glib::clone!(
                #[weak(rename_to = window)]
                self,
                move |_, _| window.choose_state(wanted)
            ));
            self.add_action(&action);
            menu.append(
                Some(&text::show_fixed(word)),
                Some(&format!("win.{}", action_name(wanted))),
            );
        }
        imp.protection_button.set_menu_model(Some(&menu));
        let back = gio::ActionEntry::builder("back-to-protected")
            .activate(|_: &Self, _, _| {
                session::with(|session| session.protect(Wanted::Protected, false, false));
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
            session::with(|session| session.protect(wanted, false, false));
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
            action.set_state(&choice.checked.to_variant());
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

    /// A change of state ended, whoever asked for it: the warning before Locked, or why nothing changed.
    pub(crate) fn protected(&self, outcome: &Outcome) {
        match outcome {
            Outcome::Done => {}
            Outcome::NeedsConfirmation { names, .. } => self.ask_lock(names),
            Outcome::Busy => self.toast(&text::app(app::Fixed::NotChangedBusy)),
            Outcome::Failed(Error::NotAuthorized) => {
                self.toast(&text::app(app::Fixed::NotChangedDenied));
            }
            Outcome::Failed(Error::NotRunning | Error::NotReady) => {
                self.alert(&text::app(app::Fixed::NotChangedNotRunning));
            }
            Outcome::NoHelper => self.alert(&text::app(app::Fixed::NotChangedNoHelper)),
            Outcome::Failed(_) => self.alert(&text::page(Page::App(app::Page::NotChanged {
                detail: outcome.detail(),
            }))),
        }
    }

    /// Asks before Locked when it would leave no keyboard or mouse that works: `names` are the ones it would stop.
    fn ask_lock(&self, names: &[String]) {
        self.present();
        let dialog = adw::AlertDialog::new(
            Some(&text::app(app::Fixed::LockedTitle)),
            Some(&text::page(Page::App(app::Page::Locked {
                names: names.join("\n"),
            }))),
        );
        dialog.add_responses(&[
            ("cancel", &text::show_fixed(app::Fixed::Cancel)),
            ("lock", &text::show_fixed(app::Fixed::LockAnyway)),
        ]);
        dialog.set_response_appearance("lock", adw::ResponseAppearance::Destructive);
        dialog.set_default_response(Some("cancel"));
        dialog.set_close_response("cancel");
        dialog.connect_response(Some("lock"), |_, _| {
            session::with(|session| session.protect(Wanted::Locked, true, false));
        });
        dialog.present(Some(self));
    }

    /// Asks how long Paused lasts, 15 minutes unless the user picks another, and says what it does.
    fn ask_pause(&self) {
        let dialog = adw::AlertDialog::new(
            Some(&text::app(app::Fixed::PauseTitle)),
            Some(&text::plain(&Message::PauseExplained)),
        );
        let lengths = gtk::Box::new(gtk::Orientation::Vertical, 6);
        let mut first: Option<gtk::CheckButton> = None;
        let mut buttons = Vec::with_capacity(LENGTHS.len());
        for (minutes, word) in LENGTHS {
            let button = gtk::CheckButton::with_label(&text::app(word));
            button.set_group(first.as_ref());
            button.set_active(minutes == PAUSE_DEFAULT);
            first.get_or_insert_with(|| button.clone());
            lengths.append(&button);
            buttons.push((minutes, button));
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
                            action
                                .state()
                                .and_then(|state| state.get::<bool>())
                                .unwrap_or_default(),
                        )
                    })
            })
            .collect()
    }

    /// Chooses Protected, Locked or Paused, as the menu does.
    pub fn choose_protection(&self, wanted: Wanted) {
        gio::prelude::ActionGroupExt::activate_action(self, action_name(wanted), None);
    }
}
