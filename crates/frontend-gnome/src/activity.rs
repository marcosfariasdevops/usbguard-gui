//! The Activity page (`ui/activity_page.blp`): what was plugged in while the app ran and what the user did about it,
//! newest first (#27). The session records it in the background, with the window closed too; this page only shows it,
//! and asks before Clear. A device chooses its own name, so every text here is plain text.

use adw::prelude::*;
use adw::subclass::prelude::*;
use gtk::glib;
use usbguard_gui_core::activity::{Entry, Event};
use usbguard_gui_core::text::Message;
use usbguard_gui_core::text::pages::app;
use usbguard_gui_core::text::pages::devices::{Fixed, Page as Devices};
use usbguard_gui_session::{ActivityView, Session};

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
        pub list: TemplateChild<gtk::ListBox>,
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

/// The icon of an entry's event, which its words go with: the outcome is never told by the icon alone.
const fn event_icon(event: Event) -> &'static str {
    match event {
        Event::PluggedAllowed | Event::Allow | Event::AllowAlways => "object-select-symbolic",
        Event::PluggedRejected => "dialog-error-symbolic",
        Event::PluggedBlocked | Event::Block => "system-lock-screen-symbolic",
    }
}

/// The time of an entry, in the user's locale; empty when it cannot be told.
fn time_label(seconds: u64) -> String {
    i64::try_from(seconds)
        .ok()
        .and_then(|seconds| glib::DateTime::from_unix_local(seconds).ok())
        .and_then(|time| time.format("%x %X").ok())
        .map_or_else(String::new, |time| time.to_string())
}

/// The row of one entry.
fn entry_row(entry: &Entry) -> adw::ActionRow {
    let name = if entry.device.is_empty() {
        text::devices(Fixed::UnnamedDevice)
    } else {
        entry.device.clone()
    };
    let outcome = text::plain(&Message::ActivityEvent(entry.event));
    let mut details = Vec::new();
    if !entry.port.is_empty() {
        details.push(text::devices_page(Devices::Port {
            port: entry.port.clone(),
        }));
    }
    let time = time_label(entry.time);
    if !time.is_empty() {
        details.push(time);
    }
    let details = details.join(" · ");
    let row = adw::ActionRow::builder()
        .use_markup(false)
        .title(&name)
        .subtitle(format!("{outcome}\n{details}"))
        .activatable(false)
        .build();
    let icon = gtk::Image::builder()
        .icon_name(event_icon(entry.event))
        .accessible_role(gtk::AccessibleRole::Presentation)
        .build();
    row.add_prefix(&icon);
    row.upcast_ref::<gtk::Widget>()
        .update_property(&[gtk::accessible::Property::Label(&text::devices_page(
            Devices::ActivityAccessible {
                device: name,
                outcome,
                details,
            },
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
        imp.list.remove_all();
        for entry in view.entries.iter().rev() {
            imp.list.append(&entry_row(entry));
        }
        imp.count.set(view.entries.len());
        imp.stack
            .set_visible_child_name(if view.entries.is_empty() {
                "empty"
            } else {
                "list"
            });
        let path = view
            .path
            .as_ref()
            .map_or_else(String::new, |path| path.display().to_string());
        let problem = view
            .problem
            .as_ref()
            .map(|problem| text::plain(&Message::activity_problem(problem, &path)));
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
    /// The titles of the entries on the list, in order, and whether the problem banner shows.
    pub fn titles(&self) -> (Vec<String>, bool) {
        let imp = self.imp();
        let mut titles = Vec::new();
        let mut child = imp.list.first_child();
        while let Some(widget) = child {
            if let Some(row) = widget.downcast_ref::<adw::ActionRow>() {
                titles.push(row.title().to_string());
            }
            child = widget.next_sibling();
        }
        (titles, imp.problem.is_revealed())
    }
}
