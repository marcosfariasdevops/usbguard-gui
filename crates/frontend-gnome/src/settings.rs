//! Settings (`ui/settings_dialog.blp`), at parity with the KDE Settings page: start with the session and in the
//! background (GNOME's form of "minimized to the tray": GNOME has no tray), and Locked while the screen is locked with
//! why it may not work and the only keyboards or mice it would stop. The session reads and writes the settings file
//! (ADR 0009) and does what each switch means; the dialog shows what the session says and forwards each change. A file
//! this version cannot use is named and left alone, and the dialog says so.

use adw::prelude::*;
use adw::subclass::prelude::*;
use gtk::glib;
use usbguard_gui_core::text::Message;
use usbguard_gui_core::text::pages::{self, Page, ports_settings};
use usbguard_gui_session::{Session, Setting, SettingsView};

use crate::session;
use crate::text;

mod imp {
    use std::cell::{Cell, RefCell};

    use adw::subclass::prelude::*;
    use gtk::glib;
    use usbguard_gui_session::SettingsView;

    #[derive(Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/marcosfarias/UsbguardGui/Gnome/settings_dialog.ui")]
    pub struct SettingsDialog {
        #[template_child]
        pub page: TemplateChild<adw::PreferencesPage>,
        #[template_child]
        pub problem_group: TemplateChild<adw::PreferencesGroup>,
        #[template_child]
        pub problem: TemplateChild<gtk::Label>,
        #[template_child]
        pub startup: TemplateChild<adw::PreferencesGroup>,
        #[template_child]
        pub autostart: TemplateChild<adw::SwitchRow>,
        #[template_child]
        pub background: TemplateChild<adw::SwitchRow>,
        #[template_child]
        pub screen_lock: TemplateChild<adw::PreferencesGroup>,
        #[template_child]
        pub lock: TemplateChild<adw::SwitchRow>,
        #[template_child]
        pub lock_out: TemplateChild<gtk::Label>,
        pub view: RefCell<Option<SettingsView>>,
        /// The helper that turns protection back on without a prompt is installed: the screen lock's switch is
        /// offered only with it, since the switch happens where nobody can answer a password prompt.
        pub helper: Cell<bool>,
        /// The switches are being set from the session's values, not by the user.
        pub showing: Cell<bool>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for SettingsDialog {
        const NAME: &'static str = "UsbguardGuiSettingsDialog";
        type Type = super::SettingsDialog;
        type ParentType = adw::PreferencesDialog;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for SettingsDialog {
        fn constructed(&self) {
            self.parent_constructed();
            self.obj().set_up();
        }
    }

    impl WidgetImpl for SettingsDialog {}
    impl AdwDialogImpl for SettingsDialog {}
    impl PreferencesDialogImpl for SettingsDialog {}
}

glib::wrapper! {
    pub struct SettingsDialog(ObjectSubclass<imp::SettingsDialog>)
        @extends adw::PreferencesDialog, adw::Dialog, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::ShortcutManager;
}

fn words(fixed: ports_settings::Fixed) -> String {
    text::plain(&Message::Fixed(pages::Fixed::PortsSettings(fixed)))
}

/// A row's title, with its mnemonic.
fn option(fixed: ports_settings::Fixed) -> String {
    text::show(&Message::Fixed(pages::Fixed::PortsSettings(fixed)))
}

impl SettingsDialog {
    /// The dialog, showing `view`; `helper` as for [`Self::set_helper`].
    #[must_use]
    pub fn new(view: &SettingsView, helper: bool) -> Self {
        let this: Self = glib::Object::new();
        this.imp().helper.set(helper);
        this.show(view);
        if view.settings.lock_on_screen_lock && helper {
            session::with(Session::check_lock_out);
        }
        this
    }

    fn set_up(&self) {
        use ports_settings::Fixed;
        let imp = self.imp();
        let title = words(Fixed::Settings);
        self.set_title(&title);
        imp.page.set_title(&title);
        imp.startup
            .set_title(&glib::markup_escape_text(&words(Fixed::Startup)));
        imp.autostart.set_title(&option(Fixed::StartWithSession));
        imp.background.set_title(&option(Fixed::StartInBackground));
        imp.background
            .set_subtitle(&glib::markup_escape_text(&words(Fixed::BackgroundNote)));
        imp.screen_lock
            .set_title(&glib::markup_escape_text(&words(Fixed::ScreenLock)));
        imp.lock.set_title(&option(Fixed::LockedWhileLocked));
        for (row, setting) in [
            (&imp.autostart, Setting::Autostart),
            (&imp.background, Setting::StartMinimized),
            (&imp.lock, Setting::LockOnScreenLock),
        ] {
            row.connect_active_notify(glib::clone!(
                #[weak(rename_to = dialog)]
                self,
                move |row| dialog.changed(setting, row.is_active())
            ));
        }
    }

    /// The user turned `setting` `on` or off.
    fn changed(&self, setting: Setting, on: bool) {
        let imp = self.imp();
        if imp.showing.get() {
            return;
        }
        session::with(|session| session.set(setting, on));
        if setting == Setting::LockOnScreenLock {
            imp.lock_out.set_visible(false);
            if on {
                session::with(Session::check_lock_out);
            }
        }
    }

    /// The settings as the session says this run uses them, and why the file is not used, if it is not.
    pub fn show(&self, view: &SettingsView) {
        use ports_settings::Fixed;
        let imp = self.imp();
        imp.view.replace(Some(view.clone()));
        imp.showing.set(true);
        imp.autostart.set_active(view.settings.autostart);
        imp.background.set_active(view.settings.start_minimized);
        imp.background.set_sensitive(view.settings.autostart);
        imp.lock.set_active(view.settings.lock_on_screen_lock);
        imp.showing.set(false);
        let path = view
            .path
            .as_ref()
            .map_or_else(String::new, |path| path.display().to_string());
        let problem = view
            .problem
            .as_ref()
            .map(|problem| text::plain(&Message::settings_problem(problem, &path)));
        imp.problem
            .set_label(problem.as_deref().unwrap_or_default());
        imp.problem_group.set_visible(problem.is_some());
        let usable = view.screen_lock_available && view.helper_keeps_state;
        // turning it off stays possible, as the way out of a lock kept after its source went
        imp.lock
            .set_sensitive(usable || view.settings.lock_on_screen_lock);
        let note = if !view.screen_lock_available {
            Fixed::LockUnavailable
        } else if view.helper_keeps_state {
            Fixed::LockNote
        } else {
            Fixed::LockHelperOld
        };
        imp.lock
            .set_subtitle(&glib::markup_escape_text(&words(note)));
        imp.screen_lock.set_visible(imp.helper.get());
    }

    /// Whether the helper is installed, as the protection state says.
    pub fn set_helper(&self, helper: bool) {
        let imp = self.imp();
        if imp.helper.replace(helper) != helper {
            imp.screen_lock.set_visible(helper);
        }
    }

    /// The input devices Locked would stop as they are next plugged in; none when another keyboard or mouse would
    /// keep working.
    pub fn lock_out_checked(&self, names: &[String]) {
        let imp = self.imp();
        let on = imp
            .view
            .borrow()
            .as_ref()
            .is_some_and(|view| view.settings.lock_on_screen_lock);
        imp.lock_out.set_label(&text::page(Page::PortsSettings(
            ports_settings::Page::LockOut {
                names: names.join("\n"),
            },
        )));
        imp.lock_out.set_visible(on && !names.is_empty());
    }
}

#[cfg(test)]
impl SettingsDialog {
    /// Each switch's state and whether it takes a click, the screen lock's group shown, and the notices shown: the
    /// file's problem and the lock-out warning.
    pub fn state(&self) -> ([(bool, bool); 3], bool, (bool, bool)) {
        let imp = self.imp();
        let row = |row: &adw::SwitchRow| (row.is_active(), row.is_sensitive());
        (
            [row(&imp.autostart), row(&imp.background), row(&imp.lock)],
            imp.screen_lock.is_visible(),
            (imp.problem_group.is_visible(), imp.lock_out.is_visible()),
        )
    }
}
