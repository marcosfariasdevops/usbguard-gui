//! The page for a change to the rules that did not end (`ui/interrupted_page.blp`): writing a policy or applying a preset
//! was cut off, and a record of it was kept. It says where the change stopped and offers both ways out, putting the old
//! rules back or finishing it, each with its password prompts and the warning when it would leave no keyboard or mouse.
//! The session found the record and settles it; this page shows what it found and forwards the choice.

use adw::prelude::*;
use adw::subclass::prelude::*;
use gtk::glib;
use usbguard_gui_core::apply::Live;
use usbguard_gui_core::text::Message;
use usbguard_gui_core::text::pages::{Page, app, guide};
use usbguard_gui_session::{FirstRunEvent, Problem, Session};

use crate::session;
use crate::text;
use crate::window::Window;

mod imp {
    use std::cell::{Cell, RefCell};

    use adw::subclass::prelude::*;
    use gtk::glib;
    use usbguard_gui_core::first_run::Interrupted;

    #[derive(Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/marcosfarias/UsbguardGui/Gnome/interrupted_page.ui")]
    pub struct InterruptedPage {
        #[template_child]
        pub busy: TemplateChild<adw::Banner>,
        #[template_child]
        pub status: TemplateChild<adw::StatusPage>,
        #[template_child]
        pub ways: TemplateChild<gtk::Box>,
        #[template_child]
        pub restore_group: TemplateChild<adw::PreferencesGroup>,
        #[template_child]
        pub restore_lockout: TemplateChild<gtk::Label>,
        #[template_child]
        pub restore: TemplateChild<gtk::Button>,
        #[template_child]
        pub finish_group: TemplateChild<adw::PreferencesGroup>,
        #[template_child]
        pub finish_lockout: TemplateChild<gtk::Label>,
        #[template_child]
        pub finish: TemplateChild<gtk::Button>,
        #[template_child]
        pub retry: TemplateChild<gtk::Button>,
        /// What the session found, while the record can be read.
        pub left: RefCell<Option<Interrupted>>,
        /// Why the record cannot be read, in words; empty when it can.
        pub unreadable: RefCell<String>,
        /// The way the user chose, to carry on after the lock-out question.
        pub restoring: Cell<bool>,
        pub dialog: RefCell<Option<adw::AlertDialog>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for InterruptedPage {
        const NAME: &'static str = "UsbguardGuiInterruptedPage";
        type Type = super::InterruptedPage;
        type ParentType = adw::Bin;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for InterruptedPage {
        fn constructed(&self) {
            self.parent_constructed();
            self.obj().set_up();
        }
    }

    impl WidgetImpl for InterruptedPage {}
    impl BinImpl for InterruptedPage {}
}

glib::wrapper! {
    pub struct InterruptedPage(ObjectSubclass<imp::InterruptedPage>)
        @extends adw::Bin, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

/// What the helper's password prompt calls the change.
fn prompt_label(restore: bool) -> String {
    text::guide(if restore {
        guide::Fixed::RestoreChange
    } else {
        guide::Fixed::FinishChange
    })
}

fn count(value: usize) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}

impl InterruptedPage {
    fn set_up(&self) {
        let imp = self.imp();
        imp.busy.set_title(&text::guide(guide::Fixed::Working));
        imp.restore_group
            .set_title(&glib::markup_escape_text(&text::guide(
                guide::Fixed::PutBack,
            )));
        imp.finish_group
            .set_title(&glib::markup_escape_text(&text::guide(
                guide::Fixed::Finish,
            )));
        imp.restore.set_label(&text::show(&Message::Fixed(
            usbguard_gui_core::text::pages::Fixed::Guide(guide::Fixed::RestoreButton),
        )));
        imp.finish.set_label(&text::show(&Message::Fixed(
            usbguard_gui_core::text::pages::Fixed::Guide(guide::Fixed::FinishButton),
        )));
        imp.retry.set_label(&text::show_fixed(app::Fixed::Retry));
        let warning = text::plain(&Message::LockoutNextRestart);
        imp.restore_lockout.set_label(&warning);
        imp.finish_lockout.set_label(&warning);
        imp.restore.connect_clicked(glib::clone!(
            #[weak(rename_to = page)]
            self,
            move |_| page.ask(true)
        ));
        imp.finish.connect_clicked(glib::clone!(
            #[weak(rename_to = page)]
            self,
            move |_| page.ask(false)
        ));
        imp.retry.connect_clicked(|_| {
            session::with(|session| {
                session.check_interrupted();
                session.retry();
            });
        });
        self.show();
    }

    /// One event of the first run's: those about an interrupted change.
    pub fn hear(&self, event: &FirstRunEvent) {
        let imp = self.imp();
        match event {
            FirstRunEvent::Busy(busy) => {
                imp.busy.set_revealed(*busy);
                for button in [&imp.restore, &imp.finish, &imp.retry] {
                    button.set_sensitive(!busy);
                }
            }
            FirstRunEvent::Checked {
                answer,
                interrupted,
            } => {
                imp.left.replace(interrupted.clone());
                imp.unreadable.replace(
                    answer
                        .journal_problem()
                        .map_or_else(String::new, text::plain),
                );
                self.show();
            }
            FirstRunEvent::Settled { answer, names } => {
                let words = answer.message.as_ref().map(text::plain);
                match answer.problem {
                    None => session::with(|session| {
                        session.check_interrupted();
                        session.retry();
                    }),
                    Some(Problem::Lockout) => self.ask_lockout(names),
                    Some(problem) => {
                        if let Some(words) = words {
                            self.alert(&words);
                        }
                        if problem == Problem::Denied {
                            session::with(Session::check_interrupted);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    /// Shows what the session found: where the change stopped and both ways out, or why the record cannot be read.
    fn show(&self) {
        let imp = self.imp();
        let unreadable = imp.unreadable.borrow().clone();
        let left = imp.left.borrow().clone();
        if !unreadable.is_empty() {
            imp.status.set_icon_name(Some("dialog-error-symbolic"));
            imp.status.set_title(&text::guide(guide::Fixed::Unreadable));
            imp.status
                .set_description(Some(&glib::markup_escape_text(&unreadable)));
            imp.ways.set_visible(false);
            return;
        }
        imp.status.set_icon_name(Some("dialog-warning-symbolic"));
        imp.status
            .set_title(&text::guide(guide::Fixed::NotFinished));
        let Some(left) = left else {
            imp.status.set_description(None);
            imp.ways.set_visible(false);
            return;
        };
        let explained = text::guide(match left.live {
            Live::Old => guide::Fixed::StillOld,
            Live::Target => guide::Fixed::AtTarget,
            Live::Mixed => guide::Fixed::Mixed,
        });
        imp.status
            .set_description(Some(&glib::markup_escape_text(&explained)));
        imp.restore_group
            .set_description(Some(&glib::markup_escape_text(&text::page(Page::Guide(
                guide::Page::Restore {
                    rules: count(left.old),
                    prompts: count(left.restore.prompts),
                },
            )))));
        imp.finish_group
            .set_description(Some(&glib::markup_escape_text(&text::page(Page::Guide(
                guide::Page::Finish {
                    rules: count(left.target),
                    prompts: count(left.finish.prompts),
                },
            )))));
        imp.restore_lockout.set_visible(
            left.restore
                .lockout
                .as_ref()
                .is_some_and(|names| !names.is_empty()),
        );
        imp.finish_lockout.set_visible(
            left.finish
                .lockout
                .as_ref()
                .is_some_and(|names| !names.is_empty()),
        );
        imp.ways.set_visible(true);
    }

    /// Settles the change the way the user chose, after the lock-out question when it would leave no keyboard or mouse.
    fn ask(&self, restore: bool) {
        let imp = self.imp();
        imp.restoring.set(restore);
        let names = imp
            .left
            .borrow()
            .as_ref()
            .and_then(|left| {
                if restore {
                    left.restore.lockout.clone()
                } else {
                    left.finish.lockout.clone()
                }
            })
            .unwrap_or_default();
        if names.is_empty() {
            settle(restore, false);
        } else {
            self.ask_lockout(&names);
        }
    }

    fn ask_lockout(&self, names: &[String]) {
        let imp = self.imp();
        if let Some(open) = imp.dialog.take() {
            open.force_close();
        }
        let restore = imp.restoring.get();
        let dialog = adw::AlertDialog::new(
            Some(&text::plain(&Message::LockoutSettleTitle { restore })),
            Some(&text::plain(&Message::LockoutSettle {
                names: names.to_vec(),
            })),
        );
        dialog.add_responses(&[
            ("cancel", &text::show_fixed(app::Fixed::Cancel)),
            (
                "continue",
                &text::show(&Message::Fixed(
                    usbguard_gui_core::text::pages::Fixed::Guide(guide::Fixed::ContinueAnyway),
                )),
            ),
        ]);
        dialog.set_response_appearance("continue", adw::ResponseAppearance::Destructive);
        dialog.set_default_response(Some("cancel"));
        dialog.set_close_response("cancel");
        dialog.connect_response(
            None,
            glib::clone!(
                #[weak(rename_to = page)]
                self,
                move |_, response| {
                    page.imp().dialog.take();
                    if response == "continue" {
                        settle(restore, true);
                    }
                }
            ),
        );
        dialog.present(self.root().as_ref());
        imp.dialog.replace(Some(dialog));
    }

    fn alert(&self, words: &str) {
        if let Some(window) = self.root().and_downcast::<Window>() {
            window.alert(words);
        }
    }
}

/// Asks the session to settle the change: `restore` the old rules, or finish it; `confirmed`: the user saw the warning.
fn settle(restore: bool, confirmed: bool) {
    session::with(|session| session.settle_interrupted(restore, confirmed, prompt_label(restore)));
}

#[cfg(test)]
impl InterruptedPage {
    /// The heading, whether the two ways out show, and whether the lock-out question is open.
    pub fn open_state(&self) -> (String, bool, bool) {
        let imp = self.imp();
        (
            imp.status.title().to_string(),
            imp.ways.is_visible(),
            imp.dialog.borrow().is_some(),
        )
    }
}
