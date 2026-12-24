//! The main window (`ui/window.blp`): the sections in a sidebar beside the page, which collapse into one column in a
//! narrow window (ADR 0030); the banner that says where the app stands with `USBGuard` while it is not connected; the
//! guide pages; and what the session orders the window to do. The protection state is `protection.rs`'s.

use adw::prelude::*;
use adw::subclass::prelude::*;
use gtk::{gio, glib};
use usbguard_gui_core::presets::NameMode;
use usbguard_gui_core::text::pages::{self, app, devices, presets};
use usbguard_gui_core::text::{Message, Question, Tone};
use usbguard_gui_session::{
    Asking, DeviceAsk, DeviceHandle, Event, Guide, Order, PresetsEvent, QuitReason, Section,
    Session, connection_banner,
};

use crate::session;
use crate::text;

/// The name of a section's page in the stack (`ui/window.blp`): the window's own name for it, which nothing shows.
const fn page_name(section: Section) -> &'static str {
    match section {
        Section::Devices => "devices",
        Section::Rules => "rules",
        Section::Presets => "presets",
        Section::Ports => "ports",
        Section::Activity => "activity",
        Section::Settings => "settings",
        Section::About => "about",
    }
}

/// A section in the sidebar: its page in the stack is named by [`page_name`]; its word and its icon.
struct Entry {
    section: Section,
    word: app::Fixed,
    icon: &'static str,
}

const SECTIONS: [Entry; 5] = [
    Entry {
        section: Section::Devices,
        word: app::Fixed::Devices,
        icon: "drive-removable-media-symbolic",
    },
    Entry {
        section: Section::Rules,
        word: app::Fixed::Rules,
        icon: "view-list-symbolic",
    },
    Entry {
        section: Section::Presets,
        word: app::Fixed::Presets,
        icon: "x-office-document-symbolic",
    },
    Entry {
        section: Section::Ports,
        word: app::Fixed::Ports,
        icon: "computer-symbolic",
    },
    Entry {
        section: Section::Activity,
        word: app::Fixed::Activity,
        icon: "document-open-recent-symbolic",
    },
];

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
        /// What the window told, oldest first, each with whether it stays until dismissed.
        #[cfg(test)]
        pub told: RefCell<Vec<(String, bool)>>,
        #[template_child]
        pub split: TemplateChild<adw::NavigationSplitView>,
        #[template_child]
        pub sidebar_page: TemplateChild<adw::NavigationPage>,
        #[template_child]
        pub menu_button: TemplateChild<gtk::MenuButton>,
        #[template_child]
        pub protection_button: TemplateChild<gtk::MenuButton>,
        #[template_child]
        pub protection_icon: TemplateChild<gtk::Image>,
        #[template_child]
        pub protection_label: TemplateChild<gtk::Label>,
        #[template_child]
        pub sections: TemplateChild<gtk::ListBox>,
        #[template_child]
        pub content_page: TemplateChild<adw::NavigationPage>,
        #[template_child]
        pub add_preset: TemplateChild<gtk::MenuButton>,
        #[template_child]
        pub save_presets: TemplateChild<gtk::Button>,
        #[template_child]
        pub new_layout: TemplateChild<gtk::Button>,
        #[template_child]
        pub ports_menu: TemplateChild<gtk::MenuButton>,
        #[template_child]
        pub clear: TemplateChild<gtk::Button>,
        #[template_child]
        pub banner: TemplateChild<adw::Banner>,
        #[template_child]
        pub protection_banner: TemplateChild<adw::Banner>,
        #[template_child]
        pub stack: TemplateChild<gtk::Stack>,
        #[template_child]
        pub devices: TemplateChild<crate::devices::DevicesPage>,
        #[template_child]
        pub rules: TemplateChild<crate::rules::RulesPage>,
        #[template_child]
        pub ports: TemplateChild<crate::ports::PortsPage>,
        #[template_child]
        pub presets: TemplateChild<crate::presets::PresetsPage>,
        #[template_child]
        pub activity: TemplateChild<crate::activity::ActivityPage>,
        #[template_child]
        pub guide: TemplateChild<crate::guide::GuidePage>,
        #[template_child]
        pub generate: TemplateChild<crate::generate::GeneratePage>,
        #[template_child]
        pub interrupted: TemplateChild<crate::interrupted::InterruptedPage>,
        #[template_child]
        pub checking: TemplateChild<adw::StatusPage>,
        /// The section the user chose.
        pub section: Cell<usize>,
        pub connection: RefCell<Option<State>>,
        pub guide_state: Cell<Guide>,
        /// The Settings dialog, while it is open.
        pub settings: RefCell<Option<glib::WeakRef<crate::settings::SettingsDialog>>>,
        /// The session's question before Locked.
        pub locked: RefCell<Option<crate::question::Open>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Window {
        const NAME: &'static str = "UsbguardGuiWindow";
        type Type = super::Window;
        type ParentType = adw::ApplicationWindow;

        fn class_init(klass: &mut Self::Class) {
            <crate::guide::GuidePage as gtk::prelude::StaticType>::static_type();
            <crate::interrupted::InterruptedPage as gtk::prelude::StaticType>::static_type();
            <crate::generate::GeneratePage as gtk::prelude::StaticType>::static_type();
            <crate::devices::DevicesPage as gtk::prelude::StaticType>::static_type();
            <crate::rules::RulesPage as gtk::prelude::StaticType>::static_type();
            <crate::activity::ActivityPage as gtk::prelude::StaticType>::static_type();
            <crate::ports::PortsPage as gtk::prelude::StaticType>::static_type();
            <crate::presets::PresetsPage as gtk::prelude::StaticType>::static_type();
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
            move |_, row| window.show_section(usize::try_from(row.index()).unwrap_or_default())
        ));
        imp.sections
            .select_row(imp.sections.row_at_index(0).as_ref());

        let menu = gio::Menu::new();
        menu.append(
            Some(&text::show_fixed(app::Fixed::Preferences)),
            Some("app.preferences"),
        );
        menu.append(
            Some(&text::show_fixed(app::Fixed::About)),
            Some("app.about"),
        );
        imp.menu_button.set_menu_model(Some(&menu));
        imp.menu_button
            .set_tooltip_text(Some(&text::app(app::Fixed::MainMenu)));

        self.add_window_actions();
        let clear_words = text::devices(devices::Fixed::Clear);
        imp.clear
            .set_tooltip_text(Some(&text::devices(devices::Fixed::ClearTooltip)));
        imp.clear
            .update_property(&[gtk::accessible::Property::Label(&clear_words)]);

        self.set_up_page_actions();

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
        for notify in ["collapsed", "show-content"] {
            imp.split.connect_notify_local(
                Some(notify),
                glib::clone!(
                    #[weak(rename_to = window)]
                    self,
                    move |_, _| window.update_page_keys()
                ),
            );
        }
        self.set_up_protection();
        self.show_page();
    }

    /// The window's own actions: the banner's, those of the pages and their keys.
    fn add_window_actions(&self) {
        let retry = gio::ActionEntry::builder("retry")
            .activate(|_: &Self, _, _| session::with(Session::retry))
            .build();
        let clear = gio::ActionEntry::builder("clear-activity")
            .activate(|window: &Self, _, _| window.imp().activity.ask_clear())
            .build();
        let show_presets = gio::ActionEntry::builder("show-presets")
            .activate(|window: &Self, _, _| window.show_section(2))
            .build();
        // the page's own shortcuts: the accelerator counts only while its page shows and no dialog is over it
        let new_preset = gio::ActionEntry::builder("new-preset")
            .activate(|window: &Self, _, _| {
                if window.visible_dialog().is_none() {
                    window.imp().presets.ask_name(NameMode::New, "", "");
                }
            })
            .build();
        let refresh = gio::ActionEntry::builder("refresh-ports")
            .activate(|window: &Self, _, _| {
                if window.visible_dialog().is_none() {
                    session::with(Session::refresh_ports);
                }
            })
            .build();
        let import = gio::ActionEntry::builder("import-preset")
            .activate(|window: &Self, _, _| window.imp().presets.ask_import())
            .build();
        let generate = gio::ActionEntry::builder("generate-preset")
            .activate(|window: &Self, _, _| {
                window.imp().presets.ask_name(NameMode::Generate, "", "");
            })
            .build();
        let save = gio::ActionEntry::builder("save-presets")
            .activate(|window: &Self, _, _| window.imp().presets.ask_save_all())
            .build();
        self.add_action_entries([
            retry,
            clear,
            show_presets,
            new_preset,
            refresh,
            import,
            generate,
            save,
        ]);
        self.set_action_enabled("clear-activity", false);
    }

    /// The words and menus of the buttons in the top bar that belong to a page: each shows with its page
    /// ([`Window::show_page_actions`]).
    fn set_up_page_actions(&self) {
        let imp = self.imp();
        let preset = |fixed| text::plain(&Message::Fixed(pages::Fixed::Presets(fixed)));
        let name = |button: &gtk::Widget, words: &str| {
            button.update_property(&[gtk::accessible::Property::Label(words)]);
        };

        let menu = gio::Menu::new();
        for (fixed, action) in [
            (presets::Fixed::NewPreset, "win.new-preset"),
            (presets::Fixed::Import, "win.import-preset"),
            (presets::Fixed::FromDevices, "win.generate-preset"),
        ] {
            let words = text::show(&Message::Fixed(pages::Fixed::Presets(fixed)));
            menu.append(Some(&words), Some(action));
        }
        imp.add_preset.set_menu_model(Some(&menu));
        let add = preset(presets::Fixed::AddPreset);
        imp.add_preset.set_tooltip_text(Some(&add));
        name(imp.add_preset.upcast_ref(), &add);
        imp.save_presets
            .set_tooltip_text(Some(&preset(presets::Fixed::SaveAllHint)));
        name(
            imp.save_presets.upcast_ref(),
            &preset(presets::Fixed::SaveAll),
        );

        self.insert_action_group("ports", imp.ports.actions().as_ref());
        imp.ports_menu
            .set_menu_model(Some(&crate::ports::PortsPage::menu()));
        let more = crate::preset_review::more_words();
        imp.ports_menu.set_tooltip_text(Some(&more));
        name(imp.ports_menu.upcast_ref(), &more);
        let layout = crate::ports::PortsPage::new_layout_words();
        imp.new_layout.set_tooltip_text(Some(&layout));
        name(imp.new_layout.upcast_ref(), &layout);
        self.show_page_actions();
    }

    /// Shows in the top bar the actions of the page on screen, as far as the session offers them.
    fn show_page_actions(&self) {
        let imp = self.imp();
        let now = imp.stack.visible_child_name();
        let on = |section| now.as_deref() == Some(page_name(section));
        imp.add_preset.set_visible(on(Section::Presets));
        imp.save_presets
            .set_visible(on(Section::Presets) && imp.presets.has_unsaved());
        imp.new_layout.set_visible(on(Section::Ports));
        imp.ports_menu.set_visible(on(Section::Ports));
        imp.clear.set_visible(on(Section::Activity));
        self.set_action_enabled("save-presets", imp.presets.can_save());
        self.set_action_enabled("generate-preset", imp.presets.can_generate());
    }

    /// One event from the session, on the main thread.
    pub fn handle(&self, event: &Event) {
        match event {
            Event::Connection(state) => {
                self.imp().devices.set_connected(state.is_connected());
                self.imp().rules.set_connected(state.is_connected());
                self.imp().connection.replace(Some(state.clone()));
                self.show_banner();
                self.show_page();
            }
            Event::Guide(guide) => {
                self.imp().guide_state.set(*guide);
                self.show_page();
            }
            Event::Window(order) => self.obey(order),
            Event::Protection(view) => {
                self.show_protection(view);
            }
            Event::Settings(view) => {
                if let Some(dialog) = self.settings_dialog() {
                    dialog.show(view);
                }
            }
            Event::Protected { outcome, .. } => self.protected(outcome),
            Event::Devices { rows, changes } => self.imp().devices.show_rows(rows, changes),
            Event::Busy(busy) => {
                self.imp().devices.set_busy(*busy);
                self.imp().ports.set_busy(*busy);
            }
            Event::FirstRun(event) => {
                self.imp().interrupted.hear(event);
                self.imp().generate.hear(event);
            }
            Event::Rules(rules) => self.imp().rules.show_rules(rules),
            Event::RulesBusy(offer) => self.imp().rules.set_offer(*offer),
            Event::RuleRemoved { outcome, label, .. } => self.imp().rules.removed(outcome, label),
            Event::DeviceFinished {
                handle,
                outcome,
                row,
                ..
            } => self.imp().devices.finished(*handle, outcome, row.as_ref()),
            Event::Ports(view) => self.imp().ports.show_ports(view),
            Event::Presets(event) => {
                if let PresetsEvent::Edited { tag, answer, .. } = event {
                    self.imp().ports.edited(*tag, answer);
                }
                self.imp().presets.hear(event);
                self.show_page_actions();
            }
            Event::Asked {
                asking,
                serial,
                question,
            } => self.ask(*asking, *serial, question),
            Event::Withdrawn(asking) => self.withdraw(*asking),
            Event::Activity(view) => {
                self.imp().activity.show(view);
                self.set_action_enabled("clear-activity", self.imp().activity.has_entries());
            }
            _ => {}
        }
    }

    /// The session's question of `asking`, on the page the change was asked from.
    fn ask(&self, asking: Asking, serial: u64, question: &Question) {
        let imp = self.imp();
        match asking {
            Asking::Block => imp.devices.ask_lockout(serial, question),
            Asking::Delete => imp.rules.ask_lockout(serial, question),
            Asking::Lock => self.ask_lock(serial, question),
            Asking::Settle => imp.interrupted.ask_lockout(serial, question),
            Asking::Apply => imp.presets.ask_apply(serial, question),
            Asking::Edit => imp.presets.ask_edit(serial, question),
            Asking::Template => imp.ports.ask_lockout(serial, question),
        }
    }

    /// The session withdrew its question of `asking`: the page closes it.
    fn withdraw(&self, asking: Asking) {
        let imp = self.imp();
        match asking {
            Asking::Block => imp.devices.withdraw_lockout(),
            Asking::Delete => imp.rules.withdraw_lockout(),
            Asking::Lock => self.withdraw_lock(),
            Asking::Settle => imp.interrupted.withdraw_lockout(),
            Asking::Apply => imp.presets.withdraw_apply(),
            Asking::Edit => imp.presets.withdraw_edit(),
            Asking::Template => imp.ports.withdraw_lockout(),
        }
    }

    /// The Settings dialog, while it is open.
    fn settings_dialog(&self) -> Option<crate::settings::SettingsDialog> {
        self.imp()
            .settings
            .borrow()
            .as_ref()
            .and_then(glib::WeakRef::upgrade)
    }

    /// Opens Settings, or raises it when it is open.
    pub fn show_settings(&self) {
        if let Some(dialog) = self.settings_dialog() {
            dialog.present(Some(self));
            return;
        }
        let mut view = None;
        session::with(|session| view = Some(session.settings()));
        let Some(view) = view else {
            return;
        };
        let dialog = crate::settings::SettingsDialog::new(&view);
        dialog.present(Some(self));
        self.imp().settings.replace(Some(dialog.downgrade()));
    }

    /// Says `toast` in passing, as it is built.
    pub fn add_toast(&self, toast: adw::Toast) {
        self.imp().toasts.add_toast(toast);
    }

    /// Says `words` in passing.
    pub fn toast(&self, words: &str) {
        #[cfg(test)]
        self.imp().told.borrow_mut().push((words.to_owned(), false));
        self.imp()
            .toasts
            .add_toast(adw::Toast::new(&glib::markup_escape_text(words)));
    }

    /// Tells `words` as their `tone` says: in passing, or until the user dismisses them.
    pub fn tell(&self, words: &str, tone: Tone) {
        if tone.stays() {
            self.alert(words);
        } else {
            self.toast(words);
        }
    }

    /// Says `words`, about something that failed, until the user dismisses them.
    fn alert(&self, words: &str) {
        #[cfg(test)]
        self.imp().told.borrow_mut().push((words.to_owned(), true));
        let toast = adw::Toast::new(&glib::markup_escape_text(words));
        toast.set_timeout(0);
        toast.set_priority(adw::ToastPriority::High);
        self.imp().toasts.add_toast(toast);
    }

    /// The banner: where the app stands with `USBGuard`, while it is not connected, as the session says it.
    fn show_banner(&self) {
        let imp = self.imp();
        let banner = imp.connection.borrow().as_ref().and_then(connection_banner);
        let retry = banner.as_ref().is_some_and(|banner| banner.action);
        imp.banner
            .set_button_label(retry.then(|| text::app(app::Fixed::Retry)).as_deref());
        imp.banner.set_revealed(banner.is_some());
        imp.banner
            .set_title(&banner.map_or_else(String::new, |banner| text::plain(&banner.words)));
    }

    /// The page the session says the state calls for over the chosen section: a guide page, the check of the
    /// daemon, or the section's own.
    fn show_page(&self) {
        use usbguard_gui_core::text::pages::guide;
        let imp = self.imp();
        let entry = SECTIONS.get(imp.section.get()).unwrap_or(&SECTIONS[0]);
        let over = imp.guide_state.get().over(entry.section);
        let (page, title) = match (over, over.explained()) {
            // a page that explains a state of the connection, laid out from what core says it holds
            (_, Some(explained)) => ("guide", imp.guide.show(explained)),
            (Guide::Interrupted, None) => {
                ("interrupted", text::guide(guide::Fixed::UnfinishedTitle))
            }
            (Guide::Generate, None) => ("generate", text::guide(guide::Fixed::SetUpTitle)),
            (Guide::Checking, None) => ("checking", text::app(entry.word)),
            // no guide over the section: its own page (the guides core explains are taken above)
            (
                Guide::None
                | Guide::NotInstalled
                | Guide::NotRunning
                | Guide::Incompatible
                | Guide::ReadsDenied,
                None,
            ) => (page_name(entry.section), text::app(entry.word)),
        };
        imp.stack.set_visible_child_name(page);
        imp.content_page.set_title(&title);
        self.show_page_actions();
        self.update_page_keys();
    }

    /// Enables or disables the window's action `name`. (`WidgetExt::action_set_enabled` does not reach an action
    /// added with `add_action_entries`.)
    fn set_action_enabled(&self, name: &str, enabled: bool) {
        if let Some(action) = self.lookup_action(name).and_downcast::<gio::SimpleAction>() {
            action.set_enabled(enabled);
        }
    }

    /// The keys of a page count only while its page shows: not behind another section, a guide page, or (in the
    /// narrow layout) the sidebar.
    fn update_page_keys(&self) {
        let imp = self.imp();
        let now = imp.stack.visible_child_name();
        let seen = !imp.split.is_collapsed() || imp.split.shows_content();
        for (action, section) in [
            ("new-preset", Section::Presets),
            ("refresh-ports", Section::Ports),
        ] {
            self.set_action_enabled(action, seen && now.as_deref() == Some(page_name(section)));
        }
    }

    /// Shows the section at `index`, as a click on its row does.
    fn show_section(&self, index: usize) {
        let imp = self.imp();
        imp.section.set(index);
        imp.sections.select_row(
            imp.sections
                .row_at_index(i32::try_from(index).unwrap_or_default())
                .as_ref(),
        );
        self.show_page();
        self.say_section();
        imp.split.set_show_content(true);
    }

    /// Tells the session which section shows, once it starts and on each change, so that it does what the section's
    /// page needs: the rules or the first run's devices listed again.
    pub fn say_section(&self) {
        let section = SECTIONS
            .get(self.imp().section.get())
            .unwrap_or(&SECTIONS[0])
            .section;
        session::with(|session| session.section_shown(section));
    }

    /// Shows the device `handle` on the Devices page and asks there what `ask` says; `raise`: the session wants
    /// the window in front for it.
    fn show_device(&self, handle: DeviceHandle, ask: DeviceAsk, raise: bool) {
        self.show_section(0);
        self.imp().devices.show_device(handle, ask);
        if raise {
            self.present();
        }
    }

    /// Does what the session orders.
    fn obey(&self, order: &Order) {
        match order {
            Order::Show => self.present(),
            Order::ShowDevice { handle, ask, raise } => self.show_device(*handle, *ask, *raise),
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

    /// What the window told since the last call, oldest first, each with whether it stays until dismissed.
    pub fn told(&self) -> Vec<(String, bool)> {
        self.imp().told.take()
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

    /// The Devices, Rules and Activity pages.
    pub fn pages(&self) -> Pages {
        let imp = self.imp();
        Pages {
            devices: imp.devices.get(),
            guide: imp.guide.get(),
            rules: imp.rules.get(),
            interrupted: imp.interrupted.get(),
            generate: imp.generate.get(),
            activity: imp.activity.get(),
            ports: imp.ports.get(),
            presets: imp.presets.get(),
        }
    }

    /// Chooses the section at `index`, as a click on its row does.
    pub fn choose(&self, index: i32) {
        let imp = self.imp();
        if let Some(row) = imp.sections.row_at_index(index) {
            row.emit_activate();
        }
    }
}

/// The pages a test reads.
#[cfg(test)]
pub struct Pages {
    pub devices: crate::devices::DevicesPage,
    pub guide: crate::guide::GuidePage,
    pub rules: crate::rules::RulesPage,
    pub interrupted: crate::interrupted::InterruptedPage,
    pub generate: crate::generate::GeneratePage,
    pub activity: crate::activity::ActivityPage,
    pub ports: crate::ports::PortsPage,
    pub presets: crate::presets::PresetsPage,
}
