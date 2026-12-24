//! The Activity page (`ui/activity_page.blp`): what was plugged in while the app ran and what the user did about it,
//! newest first, under the day it was (#27). The session records it in the background, with the window closed too; this page only shows it,
//! and asks before Clear. A device chooses its own name, so every text here is plain text.

use adw::prelude::*;
use adw::subclass::prelude::*;
use gtk::glib;
use usbguard_gui_core::activity::Entry;
use usbguard_gui_core::mark::Mark;
use usbguard_gui_core::text::pages::app;
use usbguard_gui_core::text::pages::devices::Fixed;
use usbguard_gui_core::text::{Message, RowText};
use usbguard_gui_session::{ActivityView, Session};

use crate::mark::mark_icon;
use crate::session;
use crate::text;

mod imp {
    use std::cell::Cell;

    use adw::subclass::prelude::*;
    use gtk::glib;

    #[derive(Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/marcosfarias/UsbguardGui/Gnome/activity_page.ui")]
    pub struct ActivityPage {
        #[template_child]
        pub problem: TemplateChild<adw::Banner>,
        #[template_child]
        pub stack: TemplateChild<gtk::Stack>,
        #[template_child]
        pub days: TemplateChild<gtk::Box>,
        /// The rows on the page, in order.
        #[cfg(test)]
        pub rows: std::cell::RefCell<Vec<adw::ActionRow>>,
        #[template_child]
        pub empty: TemplateChild<adw::StatusPage>,
        /// How many entries there are.
        pub count: Cell<usize>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for ActivityPage {
        const NAME: &'static str = "UsbguardGuiActivityPage";
        type Type = super::ActivityPage;
        type ParentType = adw::Bin;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for ActivityPage {
        fn constructed(&self) {
            self.parent_constructed();
            self.obj().set_up();
        }
    }

    impl WidgetImpl for ActivityPage {}
    impl BinImpl for ActivityPage {}
}

glib::wrapper! {
    pub struct ActivityPage(ObjectSubclass<imp::ActivityPage>)
        @extends adw::Bin, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

/// When an entry was, in the user's time zone; `None` when it cannot be told.
fn when(entry: &Entry) -> Option<glib::DateTime> {
    i64::try_from(entry.time)
        .ok()
        .and_then(|seconds| glib::DateTime::from_unix_local(seconds).ok())
}

/// `time` as `format` writes it in the user's locale; empty when it cannot be told.
fn written(time: Option<&glib::DateTime>, format: &str) -> String {
    time.and_then(|time| time.format(format).ok())
        .map_or_else(String::new, |time| time.to_string())
}

/// What heads the entries of the day `time` is in: Today, Yesterday, else its date.
fn day_label(time: Option<&glib::DateTime>) -> String {
    let now = glib::DateTime::now_local().ok();
    let yesterday = now.as_ref().and_then(|now| now.add_days(-1).ok());
    let same = |other: Option<&glib::DateTime>| {
        time.zip(other)
            .is_some_and(|(time, other)| time.ymd() == other.ymd())
    };
    if same(now.as_ref()) {
        text::devices(Fixed::Today)
    } else if same(yesterday.as_ref()) {
        text::devices(Fixed::Yesterday)
    } else {
        written(time, "%A, %x")
    }
}

/// The row of one entry, `time` when it was.
fn entry_row(entry: &Entry, time: Option<&glib::DateTime>) -> adw::ActionRow {
    let row = adw::ActionRow::builder()
        .use_markup(false)
        .title(text::row(&RowText::activity_title(entry)))
        .subtitle(text::plain(&Message::activity_line(entry)))
        .activatable(false)
        .build();
    let icon = gtk::Image::builder()
        .icon_name(mark_icon(Mark::of_event(entry.event)))
        .accessible_role(gtk::AccessibleRole::Presentation)
        .build();
    row.add_prefix(&icon);
    let clock = gtk::Label::builder()
        .label(written(time, "%X"))
        .css_classes(["dimmed", "numeric"])
        .build();
    row.add_suffix(&clock);
    row.upcast_ref::<gtk::Widget>()
        .update_property(&[gtk::accessible::Property::Label(&text::plain(
            &Message::activity_accessible(entry, &written(time, "%x %X")),
        ))]);
    row
}

impl ActivityPage {
    fn set_up(&self) {
        let imp = self.imp();
        imp.empty.set_title(&text::devices(Fixed::NothingYet));
        imp.empty
            .set_description(Some(&glib::markup_escape_text(&text::devices(
                Fixed::NothingYetExplained,
            ))));
        imp.stack.set_visible_child_name("empty");
    }

    /// The activity as the session sent it, oldest first; shown newest first.
    pub fn show(&self, view: &ActivityView) {
        let imp = self.imp();
        while let Some(day) = imp.days.first_child() {
            imp.days.remove(&day);
        }
        #[cfg(test)]
        imp.rows.borrow_mut().clear();
        let mut group: Option<(String, adw::PreferencesGroup)> = None;
        for entry in view.entries.iter().rev() {
            let time = when(entry);
            let day = day_label(time.as_ref());
            let list = match group.take() {
                Some((title, list)) if title == day => list,
                _ => {
                    let list = adw::PreferencesGroup::builder()
                        .title(glib::markup_escape_text(&day))
                        .build();
                    imp.days.append(&list);
                    list
                }
            };
            let row = entry_row(entry, time.as_ref());
            list.add(&row);
            #[cfg(test)]
            imp.rows.borrow_mut().push(row);
            group = Some((day, list));
        }
        imp.count.set(view.entries.len());
        imp.stack
            .set_visible_child_name(if view.entries.is_empty() {
                "empty"
            } else {
                "list"
            });
        let problem = view
            .problem
            .as_ref()
            .map(|problem| text::plain(&Message::activity_problem(problem, view.path.as_deref())));
        imp.problem
            .set_title(problem.as_deref().unwrap_or_default());
        imp.problem.set_revealed(problem.is_some());
    }

    /// Whether there is anything to clear.
    pub fn has_entries(&self) -> bool {
        self.imp().count.get() > 0
    }

    /// Asks before removing every entry.
    pub fn ask_clear(&self) {
        let dialog = adw::AlertDialog::new(
            Some(&text::devices(Fixed::ClearTitle)),
            Some(&text::devices(Fixed::ClearText)),
        );
        dialog.add_responses(&[
            ("cancel", &text::show_fixed(app::Fixed::Cancel)),
            ("clear", &text::show_devices(Fixed::ClearButton)),
        ]);
        dialog.set_response_appearance("clear", adw::ResponseAppearance::Destructive);
        dialog.set_default_response(Some("cancel"));
        dialog.set_close_response("cancel");
        dialog.connect_response(Some("clear"), |_, _| {
            session::with(Session::clear_activity);
        });
        dialog.present(self.root().as_ref());
    }
}

#[cfg(test)]
impl ActivityPage {
    /// The titles of the entries on the page, in order, and whether the problem banner shows.
    pub fn titles(&self) -> (Vec<String>, bool) {
        let imp = self.imp();
        let titles = imp
            .rows
            .borrow()
            .iter()
            .map(|row| row.title().to_string())
            .collect();
        (titles, imp.problem.is_revealed())
    }

    /// How many days the entries are under.
    pub fn days(&self) -> usize {
        std::iter::successors(self.imp().days.first_child(), WidgetExt::next_sibling).count()
    }
}
