//! The main window (`ui/window.blp`): the sections in a sidebar beside the page, which collapse into one column in a
//! narrow window (ADR 0030); the banner that says where the app stands with `USBGuard` while it is not connected; the
//! guide pages; and what the session orders the window to do.

use adw::prelude::*;
use adw::subclass::prelude::*;
use gtk::{gio, glib};
use usbguard_gui_core::connection::State;
use usbguard_gui_core::text::pages::{Page, app};
use usbguard_gui_session::{Event, Guide, Order, QuitReason, Session};

use crate::session;
use crate::text;

/// A section of the window: its name in the stack, its word and its icon.
struct Section {
    name: &'static str,
    word: app::Fixed,
    icon: &'static str,
}

const SECTIONS: [Section; 5] = [
    Section {
        name: "devices",
        word: app::Fixed::Devices,
        icon: "drive-removable-media-symbolic",
    },
    Section {
        name: "rules",
        word: app::Fixed::Rules,
        icon: "view-list-symbolic",
    },
    Section {
        name: "presets",
        word: app::Fixed::Presets,
        icon: "emblem-documents-symbolic",
    },
    Section {
        name: "ports",
        word: app::Fixed::Ports,
        icon: "computer-symbolic",
    },
    Section {
        name: "activity",
        word: app::Fixed::Activity,
        icon: "document-open-recent-symbolic",
    },
];

/// The sections a guide page does not cover: they read no state of the daemon, so they stay open while it is not
/// reached, as in the KDE app.
const BESIDE_THE_GUIDE: [&str; 2] = ["presets", "activity"];

mod imp {
    use std::cell::{Cell, RefCell};

    use adw::subclass::prelude::*;
    use gtk::glib;
    use usbguard_gui_core::connection::State;
    use usbguard_gui_session::Guide;

    #[derive(Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/marcosfarias/UsbguardGui/Gnome/window.ui")]
    pub struct Window {
        #[template_child]
        pub toasts: TemplateChild<adw::ToastOverlay>,
        #[template_child]
        pub split: TemplateChild<adw::NavigationSplitView>,
        #[template_child]
        pub sidebar_page: TemplateChild<adw::NavigationPage>,
        #[template_child]
        pub menu_button: TemplateChild<gtk::MenuButton>,
        #[template_child]
        pub sections: TemplateChild<gtk::ListBox>,
        #[template_child]
        pub content_page: TemplateChild<adw::NavigationPage>,
        #[template_child]
        pub banner: TemplateChild<adw::Banner>,
        #[template_child]
        pub stack: TemplateChild<gtk::Stack>,
        #[template_child]
        pub guide: TemplateChild<crate::guide::GuidePage>,
        #[template_child]
        pub checking: TemplateChild<adw::StatusPage>,
        /// The section the user chose.
        pub section: Cell<usize>,
        pub connection: RefCell<Option<State>>,
        pub guide_state: Cell<Guide>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Window {
        const NAME: &'static str = "UsbguardGuiWindow";
        type Type = super::Window;
        type ParentType = adw::ApplicationWindow;

        fn class_init(klass: &mut Self::Class) {
            <crate::guide::GuidePage as gtk::prelude::StaticType>::static_type();
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for Window {
        fn constructed(&self) {
            self.parent_constructed();
            self.obj().set_up();
        }
    }

    impl WidgetImpl for Window {}

    impl WindowImpl for Window {
        // the session decides what closing does: hide, or quit (ADR 0024)
        fn close_request(&self) -> glib::Propagation {
            crate::session::with(usbguard_gui_session::Session::window_closed);
            glib::Propagation::Stop
        }
    }

    impl ApplicationWindowImpl for Window {}
    impl AdwApplicationWindowImpl for Window {}
}

glib::wrapper! {
    pub struct Window(ObjectSubclass<imp::Window>)
        @extends adw::ApplicationWindow, gtk::ApplicationWindow, gtk::Window, gtk::Widget,
        @implements gio::ActionGroup, gio::ActionMap, gtk::Accessible, gtk::Buildable,
            gtk::ConstraintTarget, gtk::Native, gtk::Root, gtk::ShortcutManager;
}

impl Window {
    #[must_use]
    pub fn new(app: &adw::Application) -> Self {
        glib::Object::builder().property("application", app).build()
    }

    /// The words, the sections, the menu, the actions and what the window reports to the session.
    fn set_up(&self) {
        let imp = self.imp();
        let title = text::app(app::Fixed::Title);
        self.set_title(Some(&title));
        imp.sidebar_page.set_title(&title);
        for section in &SECTIONS {
            let row = gtk::Box::builder().spacing(12).build();
            row.append(&gtk::Image::from_icon_name(section.icon));
            row.append(&gtk::Label::new(Some(&text::app(section.word))));
            imp.sections.append(&row);
        }
        imp.sections.connect_row_activated(glib::clone!(
            #[weak(rename_to = window)]
            self,
            move |_, row| {
                window
                    .imp()
                    .section
                    .set(usize::try_from(row.index()).unwrap_or_default());
                window.show_page();
                window.imp().split.set_show_content(true);
            }
        ));
        imp.sections
            .select_row(imp.sections.row_at_index(0).as_ref());

        let menu = gio::Menu::new();
        menu.append(
            Some(&text::show_fixed(app::Fixed::Settings)),
            Some("app.preferences"),
        );
        menu.append(
            Some(&text::show_fixed(app::Fixed::About)),
            Some("app.about"),
        );
        menu.append(Some(&text::show_fixed(app::Fixed::Quit)), Some("app.quit"));
        imp.menu_button.set_menu_model(Some(&menu));
        imp.menu_button
            .set_tooltip_text(Some(&text::app(app::Fixed::MainMenu)));

        let retry = gio::ActionEntry::builder("retry")
            .activate(|_: &Self, _, _| session::with(Session::retry))
            .build();
        self.add_action_entries([retry]);

        imp.checking.set_title(&text::app(app::Fixed::Checking));
        imp.banner
            .set_button_label(Some(&text::app(app::Fixed::Retry)));

        self.connect_visible_notify(|window| {
            let shown = window.is_visible();
            session::with(|session| session.window_shown(shown));
        });
        self.connect_is_active_notify(|window| {
            let active = window.is_active();
            session::with(|session| session.window_active(active));
        });
        self.show_page();
    }

    /// One event from the session, on the main thread.
    pub fn handle(&self, event: &Event) {
        match event {
            Event::Connection(state) => {
                self.imp().connection.replace(Some(state.clone()));
                self.show_banner();
                self.show_page();
            }
            Event::Guide(guide) => {
                self.imp().guide_state.set(*guide);
                self.show_page();
            }
            Event::Window(order) => self.obey(order),
            _ => {}
        }
    }

    /// Says `words` in passing.
    pub fn toast(&self, words: &str) {
        self.imp()
            .toasts
            .add_toast(adw::Toast::new(&glib::markup_escape_text(words)));
    }

    /// The banner: where the app stands with `USBGuard`, while it is not connected.
    fn show_banner(&self) {
        let imp = self.imp();
        let connection = imp.connection.borrow();
        let words = match connection.as_ref() {
            None | Some(State::Connected { .. }) => None,
            Some(State::Connecting) => Some(text::app(app::Fixed::Connecting)),
            Some(State::NotRunning) => Some(text::app(app::Fixed::NotRunning)),
            Some(State::NotInstalled) => Some(text::app(app::Fixed::NotInstalled)),
            Some(State::Incompatible(_)) => Some(text::page(Page::App(app::Page::NotSupported))),
            Some(State::ReadsDenied) => Some(text::app(app::Fixed::ReadsDenied)),
            Some(State::Error(detail)) if detail.is_empty() => {
                Some(text::app(app::Fixed::NoAnswer))
            }
            Some(State::Error(detail)) => Some(text::page(Page::App(app::Page::NotConnected {
                detail: detail.clone(),
            }))),
        };
        // why: while it connects there is nothing to retry; the banner only says so
        let button = !matches!(connection.as_ref(), Some(State::Connecting));
        imp.banner
            .set_button_label(button.then(|| text::app(app::Fixed::Retry)).as_deref());
        imp.banner.set_title(words.as_deref().unwrap_or_default());
        imp.banner.set_revealed(words.is_some());
    }

    /// The page the state calls for: a guide page, the check of the daemon, or the chosen section.
    fn show_page(&self) {
        let imp = self.imp();
        let section = SECTIONS.get(imp.section.get()).unwrap_or(&SECTIONS[0]);
        let guided = !BESIDE_THE_GUIDE.contains(&section.name);
        let guide = imp.guide_state.get();
        if guided && guide == Guide::Checking {
            imp.stack.set_visible_child_name("checking");
            imp.content_page.set_title(&text::app(section.word));
        } else if let Some(title) = guided.then(|| imp.guide.show(guide)).flatten() {
            imp.stack.set_visible_child_name("guide");
            imp.content_page.set_title(&title);
        } else {
            imp.stack.set_visible_child_name(section.name);
            imp.content_page.set_title(&text::app(section.word));
        }
    }

    /// Does what the session orders.
    fn obey(&self, order: &Order) {
        match order {
            Order::Show | Order::ShowDevice { .. } => self.present(),
            Order::Hide => self.set_visible(false),
            Order::Raise { token } => {
                if let Some(token) = token {
                    self.set_startup_id(token);
                }
                self.present();
            }
            Order::ConfirmQuit(reason) => self.confirm_quit(reason),
            Order::Quit { code } => {
                session::quit_with(*code);
                if let Some(app) = self.application() {
                    app.quit();
                }
            }
            Order::Say(message) => self.toast(&text::plain(message)),
        }
    }

    /// Shows the window and asks to confirm Quit, saying why it matters.
    fn confirm_quit(&self, reason: &QuitReason) {
        self.present();
        let dialog = adw::AlertDialog::new(
            Some(&text::app(app::Fixed::QuitTitle)),
            Some(&text::plain(&reason.message())),
        );
        dialog.add_responses(&[
            ("cancel", &text::show_fixed(app::Fixed::Cancel)),
            ("quit", &text::show_fixed(app::Fixed::QuitButton)),
        ]);
        dialog.set_response_appearance("quit", adw::ResponseAppearance::Destructive);
        dialog.set_default_response(Some("cancel"));
        dialog.set_close_response("cancel");
        dialog.connect_response(Some("quit"), |_, _| {
            session::with(Session::quit_confirmed);
        });
        dialog.present(Some(self));
    }
}

#[cfg(test)]
impl Window {
    /// What the banner says, while it shows.
    pub fn banner_words(&self) -> Option<String> {
        let banner = &self.imp().banner;
        banner.is_revealed().then(|| banner.title().to_string())
    }

    /// The name of the page on screen, and the content's title.
    pub fn page(&self) -> (String, String) {
        let imp = self.imp();
        (
            imp.stack
                .visible_child_name()
                .map_or_else(String::new, |name| name.to_string()),
            imp.content_page.title().to_string(),
        )
    }

    /// Chooses the section at `index`, as a click on its row does.
    pub fn choose(&self, index: i32) {
        let imp = self.imp();
        if let Some(row) = imp.sections.row_at_index(index) {
            row.emit_activate();
        }
    }
}
