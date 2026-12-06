//! The first run (`ui/generate_page.blp`): `USBGuard` runs with no rules, so it blocks every device; the user chooses the
//! connected devices to allow and the rules for them are written, after a confirmation, through the password prompt.
//! A device left unticked gets no rule and stays blocked. What is offered, what is ticked at first, the rules a choice
//! writes, what it costs and whether it would leave no keyboard or mouse are core's and the session's; this page keeps
//! what is ticked ([`Selection`]) and forwards it. Nothing is changed until the user asks (ADR 0009).

use adw::prelude::*;
use adw::subclass::prelude::*;
use gtk::glib;
use usbguard_gui_core::devices::Kind;
use usbguard_gui_core::first_run::{Candidate, Selection};
use usbguard_gui_core::text::Message;
use usbguard_gui_core::text::pages::{self, Page, app, guide};
use usbguard_gui_session::{Answer, FirstRunEvent, Problem, Session};

use crate::session;
use crate::text;
use crate::window::Window;

mod imp {
    use std::cell::{Cell, RefCell};

    use adw::subclass::prelude::*;
    use gtk::glib;
    use usbguard_gui_core::first_run::{Review, Selection};

    #[derive(Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/marcosfarias/UsbguardGui/Gnome/generate_page.ui")]
    pub struct GeneratePage {
        #[template_child]
        pub waiting: TemplateChild<adw::Banner>,
        #[template_child]
        pub lockout: TemplateChild<adw::Banner>,
        #[template_child]
        pub intro: TemplateChild<gtk::Label>,
        #[template_child]
        pub unticked: TemplateChild<gtk::Label>,
        #[template_child]
        pub list: TemplateChild<gtk::ListBox>,
        #[template_child]
        pub rules_group: TemplateChild<adw::PreferencesGroup>,
        #[template_child]
        pub rules: TemplateChild<gtk::Label>,
        #[template_child]
        pub not_now: TemplateChild<gtk::Button>,
        #[template_child]
        pub apply: TemplateChild<gtk::Button>,
        /// The devices to choose from, and which are ticked.
        pub choice: RefCell<Selection>,
        /// What the latest choice would write.
        pub review: RefCell<Option<Review>>,
        /// A first-run job runs.
        pub busy: Cell<bool>,
        /// From the confirmation until the answer: the password prompts are open.
        pub applying: Cell<bool>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for GeneratePage {
        const NAME: &'static str = "UsbguardGuiGeneratePage";
        type Type = super::GeneratePage;
        type ParentType = adw::Bin;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for GeneratePage {
        fn constructed(&self) {
            self.parent_constructed();
            self.obj().set_up();
        }
    }

    impl WidgetImpl for GeneratePage {}
    impl BinImpl for GeneratePage {}
}

glib::wrapper! {
    pub struct GeneratePage(ObjectSubclass<imp::GeneratePage>)
        @extends adw::Bin, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

fn words(fixed: guide::Fixed) -> String {
    text::guide(fixed)
}

/// A word of the page with its mnemonic, for a button or a dialog's response.
fn show_words(fixed: guide::Fixed) -> String {
    text::show(&Message::Fixed(pages::Fixed::Guide(fixed)))
}

fn count(value: usize) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}

/// What is said about a device in the list, and whether it is a warning rather than a note.
fn call_out(candidate: &Candidate) -> Option<(String, bool)> {
    let fixed = if candidate.required {
        return Some((words(guide::Fixed::CallOutAlways), false));
    } else if candidate.external && candidate.storage {
        guide::Fixed::CallOutExternalStorage
    } else if candidate.storage {
        guide::Fixed::CallOutStorage
    } else if candidate.external {
        guide::Fixed::CallOutExternal
    } else {
        return None;
    };
    Some((words(fixed), true))
}

impl GeneratePage {
    fn set_up(&self) {
        let imp = self.imp();
        imp.waiting
            .set_title(&words(guide::Fixed::WaitingForPrompt));
        imp.intro.set_label(&words(guide::Fixed::GenerateIntro));
        imp.unticked
            .set_label(&words(guide::Fixed::GenerateUnticked));
        imp.rules_group.set_title(&glib::markup_escape_text(&words(
            guide::Fixed::RulesToWrite,
        )));
        imp.rules
            .update_property(&[gtk::accessible::Property::Label(&words(
                guide::Fixed::RulesToWriteText,
            ))]);
        imp.not_now.set_label(&show_words(guide::Fixed::NotNow));
        imp.apply.set_label(&show_words(guide::Fixed::ApplyRules));
        imp.not_now
            .connect_clicked(|_| session::with(Session::skip_first_run));
        imp.apply.connect_clicked(glib::clone!(
            #[weak(rename_to = page)]
            self,
            move |_| page.confirm()
        ));
        self.show_review();
    }

    /// One event of the first run's: those about writing a first policy.
    pub fn hear(&self, event: &FirstRunEvent) {
        let imp = self.imp();
        match event {
            FirstRunEvent::Busy(busy) => {
                imp.busy.set(*busy);
                self.show_review();
            }
            FirstRunEvent::Loaded { answer, candidates } => {
                imp.choice.replace(Selection::new(candidates.clone()));
                self.show_devices();
                self.answered(answer);
            }
            FirstRunEvent::Reviewed { answer, review } => {
                imp.review.replace(review.clone());
                self.show_review();
                self.answered(answer);
            }
            FirstRunEvent::Generated {
                answer, unfinished, ..
            } => {
                imp.applying.set(false);
                self.show_review();
                self.generated(answer, *unfinished);
            }
            FirstRunEvent::Checked { .. } | FirstRunEvent::Settled { .. } => {}
        }
    }

    /// What came of listing the devices or reviewing a choice.
    fn answered(&self, answer: &Answer) {
        match answer.problem {
            None => {}
            // someone else made a policy meanwhile
            Some(Problem::NotEmpty) => session::with(Session::retry),
            Some(_) => self.say(answer, true),
        }
    }

    /// What came of writing the rules: the window moves on once the policy is read again.
    fn generated(&self, answer: &Answer, unfinished: bool) {
        match answer.problem {
            None | Some(Problem::NotEmpty) => session::with(Session::retry),
            Some(Problem::Pending) => session::with(Session::check_interrupted),
            Some(Problem::Lockout | Problem::NothingChosen) => self.say(answer, false),
            Some(problem) => {
                if !unfinished || problem == Problem::NotRunning {
                    self.say(answer, !unfinished);
                }
                if unfinished {
                    session::with(Session::check_interrupted);
                }
            }
        }
    }

    /// Tells the answer's words, as a failure that stays until dismissed or in passing.
    fn say(&self, answer: &Answer, failure: bool) {
        let (Some(message), Some(window)) = (
            answer.message.as_ref(),
            self.root().and_downcast::<Window>(),
        ) else {
            return;
        };
        let words = text::plain(message);
        if failure {
            window.alert(&words);
        } else {
            window.toast(&words);
        }
    }

    /// The devices to choose from, as listed.
    fn show_devices(&self) {
        let imp = self.imp();
        imp.list.remove_all();
        let entries = imp.choice.borrow().entries().to_vec();
        for (at, (candidate, chosen)) in entries.iter().enumerate() {
            imp.list.append(&self.device_row(at, candidate, *chosen));
        }
        imp.list.set_visible(!entries.is_empty());
        self.show_review();
    }

    /// A device of the list with its box to tick; a root hub is always allowed and not a choice.
    fn device_row(&self, at: usize, candidate: &Candidate, chosen: bool) -> adw::ActionRow {
        let device = &candidate.row;
        let kind = device.kinds.first().copied().unwrap_or(Kind::Other);
        let kind_name = text::plain(&Message::DeviceKind(kind));
        let title = if device.label().is_empty() {
            words(guide::Fixed::UnnamedDevice)
        } else {
            device.label().to_owned()
        };
        let maker = [device.vendor.as_str(), device.product.as_str()]
            .iter()
            .filter(|part| !part.is_empty())
            .copied()
            .collect::<Vec<_>>()
            .join(" ");
        let mut lines = Vec::new();
        if !maker.is_empty() {
            lines.push(text::page(Page::Guide(guide::Page::Maker {
                maker: maker.clone(),
                id: device.id.clone(),
            })));
        } else if !device.id.is_empty() {
            lines.push(device.id.clone());
        }
        lines.push(text::page(Page::Guide(guide::Page::KindPort {
            kind: kind_name.clone(),
            port: device.port.clone(),
        })));
        let said = call_out(candidate);
        if let Some((words, _)) = &said {
            lines.push(words.clone());
        }
        let row = adw::ActionRow::builder()
            .title(title.as_str())
            .subtitle(lines.join("\n"))
            .use_markup(false)
            .build();
        row.add_prefix(&gtk::Image::from_icon_name(&crate::devices::kind_icon(
            kind,
        )));
        if let Some((_, warning)) = said {
            let icon = gtk::Image::from_icon_name(if warning {
                "dialog-warning-symbolic"
            } else {
                "dialog-information-symbolic"
            });
            icon.set_accessible_role(gtk::AccessibleRole::Presentation);
            if warning {
                icon.add_css_class("warning");
            }
            row.add_suffix(&icon);
        }
        let check = gtk::CheckButton::builder()
            .active(chosen)
            .valign(gtk::Align::Center)
            .sensitive(!candidate.required)
            .build();
        check.update_property(&[gtk::accessible::Property::Label(&text::page(Page::Guide(
            guide::Page::Device {
                name: title,
                kind: kind_name,
                port: device.port.clone(),
                call_out: call_out(candidate).map_or_default(|(words, _)| words),
            },
        )))]);
        check.update_property(&[gtk::accessible::Property::Description(&maker)]);
        check.connect_toggled(glib::clone!(
            #[weak(rename_to = page)]
            self,
            move |check| page.tick(at, check.is_active())
        ));
        row.add_prefix(&check);
        row.set_activatable_widget(Some(&check));
        row
    }

    /// Ticks or unticks the device at `at`, and asks what the choice would write.
    fn tick(&self, at: usize, chosen: bool) {
        let changed = self.imp().choice.borrow_mut().set_chosen(at, chosen);
        if let Some(chosen) = changed {
            session::with(|session| session.review_choice(chosen));
        }
    }

    /// What the choice would write, what it costs, and whether it may be written.
    fn show_review(&self) {
        let imp = self.imp();
        let review = imp.review.borrow().clone();
        let (rules, prompts, lockout) = review.map_or_else(
            || (Vec::new(), 0, Vec::new()),
            |review| {
                (
                    review.rules,
                    review.prompts,
                    review.lockout.unwrap_or_default(),
                )
            },
        );
        imp.rules.set_label(&rules.join("\n"));
        imp.rules.set_visible(!rules.is_empty());
        imp.rules_group
            .set_description(Some(&glib::markup_escape_text(&text::page(Page::Guide(
                guide::Page::RulesToWrite {
                    rules: count(rules.len()),
                    prompts: count(prompts),
                },
            )))));
        let applying = imp.applying.get();
        imp.waiting.set_revealed(applying);
        imp.lockout
            .set_title(&text::plain(&Message::LockoutGenerate {
                names: lockout.clone(),
            }));
        imp.lockout.set_revealed(!lockout.is_empty() && !applying);
        let busy = imp.busy.get();
        imp.apply
            .set_sensitive(!rules.is_empty() && lockout.is_empty() && !busy);
        imp.not_now.set_sensitive(!busy);
        imp.list.set_sensitive(!busy);
    }

    /// Asks to confirm writing the rules: how many, and how many password prompts follow.
    fn confirm(&self) {
        let (rules, prompts) = self
            .imp()
            .review
            .borrow()
            .as_ref()
            .map_or((0, 0), |review| (review.rules.len(), review.prompts));
        let dialog = adw::AlertDialog::new(
            Some(&words(guide::Fixed::WriteTitle)),
            Some(&text::page(Page::Guide(guide::Page::WriteConfirm {
                rules: count(rules),
                prompts: count(prompts),
            }))),
        );
        dialog.add_responses(&[
            ("cancel", &text::show_fixed(app::Fixed::Cancel)),
            ("write", &show_words(guide::Fixed::WriteRules)),
        ]);
        dialog.set_response_appearance("write", adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some("write"));
        dialog.set_close_response("cancel");
        dialog.connect_response(
            Some("write"),
            glib::clone!(
                #[weak(rename_to = page)]
                self,
                move |_, _| page.write()
            ),
        );
        dialog.present(self.root().as_ref());
    }

    /// Writes the rules for the ticked devices and allows them now.
    fn write(&self) {
        let imp = self.imp();
        imp.applying.set(true);
        self.show_review();
        let chosen = imp.choice.borrow().chosen();
        let label = words(guide::Fixed::GenerateChange);
        session::with(|session| session.generate_policy(chosen, label));
    }
}

#[cfg(test)]
impl GeneratePage {
    /// The devices' titles with whether each is ticked, whether Apply takes a click, and whether the lock-out warning
    /// shows.
    pub fn open_state(&self) -> (Vec<(String, bool)>, bool, bool) {
        let imp = self.imp();
        let mut rows = Vec::new();
        let mut child = imp.list.first_child();
        while let Some(widget) = child {
            if let Some(row) = widget.downcast_ref::<adw::ActionRow>() {
                let ticked = row
                    .activatable_widget()
                    .and_downcast::<gtk::CheckButton>()
                    .is_some_and(|check| check.is_active());
                rows.push((row.title().to_string(), ticked));
            }
            child = widget.next_sibling();
        }
        (rows, imp.apply.is_sensitive(), imp.lockout.is_revealed())
    }

    /// Ticks or unticks the device at `at`, as a click on its box does.
    pub fn set_ticked(&self, at: i32, ticked: bool) {
        if let Some(check) = self
            .imp()
            .list
            .row_at_index(at)
            .and_downcast::<adw::ActionRow>()
            .and_then(|row| row.activatable_widget())
            .and_downcast::<gtk::CheckButton>()
        {
            check.set_active(ticked);
        }
    }
}
