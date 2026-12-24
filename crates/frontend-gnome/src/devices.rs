//! The Devices page (`ui/devices_page.blp`, `ui/device_row.blp`): the connected devices in two boxed lists, the blocked
//! ones and the allowed ones, each with its kind, how it is connected and its port, the action its state asks for, and the
//! others in its menu; the question Allow always asks,
//! the lock-out warning before a Block, and what came of an action. The session decides and acts; the page shows the
//! rows it sends, as they change, and forwards what the user chose.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use adw::subclass::prelude::*;
use gtk::{gio, glib};
use usbguard_gui_core::devices::{Action, Change, Group, Kind, Offer, Outcome, Row};
use usbguard_gui_core::text::pages::app;
use usbguard_gui_core::text::pages::devices::Fixed;
use usbguard_gui_core::text::{Message, Question, RowText};
use usbguard_gui_session::{Asking, DeviceAsk, DeviceHandle};

use crate::preset_review::more_words;
use crate::session;
use crate::text;
use crate::window::Window;

mod imp {
    use std::cell::{Cell, RefCell};

    use adw::subclass::prelude::*;
    use gtk::glib;
    use usbguard_gui_core::devices::Row;
    use usbguard_gui_session::DeviceHandle;

    /// A dialog open for a device; `closed` once the page has closed it, so that its response does nothing.
    pub struct Open {
        pub handle: DeviceHandle,
        pub dialog: adw::AlertDialog,
        pub closed: std::rc::Rc<std::cell::Cell<bool>>,
    }

    #[derive(Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/marcosfarias/UsbguardGui/Gnome/devices_page.ui")]
    pub struct DevicesPage {
        #[template_child]
        pub busy: TemplateChild<adw::Banner>,
        #[template_child]
        pub stack: TemplateChild<gtk::Stack>,
        #[template_child]
        pub blocked_group: TemplateChild<adw::PreferencesGroup>,
        #[template_child]
        pub blocked: TemplateChild<gtk::ListBox>,
        #[template_child]
        pub allowed_group: TemplateChild<adw::PreferencesGroup>,
        #[template_child]
        pub allowed: TemplateChild<gtk::ListBox>,
        #[template_child]
        pub empty: TemplateChild<adw::StatusPage>,
        /// The rows as the session sent them last, in the list's order.
        pub rows: RefCell<Vec<Row>>,
        /// A device request waits for its password prompt.
        pub waiting: Cell<bool>,
        pub always: RefCell<Option<Open>>,
        /// The session's question before a Block that may leave no keyboard or mouse.
        pub lockout: RefCell<Option<crate::question::Open>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for DevicesPage {
        const NAME: &'static str = "UsbguardGuiDevicesPage";
        type Type = super::DevicesPage;
        type ParentType = adw::Bin;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for DevicesPage {
        fn constructed(&self) {
            self.parent_constructed();
            self.obj().set_up();
        }
    }

    impl WidgetImpl for DevicesPage {}
    impl BinImpl for DevicesPage {}

    #[derive(Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/marcosfarias/UsbguardGui/Gnome/device_row.ui")]
    pub struct DeviceRow {
        #[template_child]
        pub icon: TemplateChild<gtk::Image>,
        #[template_child]
        pub action: TemplateChild<gtk::Button>,
        #[template_child]
        pub more: TemplateChild<gtk::MenuButton>,
        /// The row's actions, the button's and the menu's.
        pub actions: gtk::gio::SimpleActionGroup,
        /// What the row offers, as it was shown last.
        pub offer: Cell<Option<usbguard_gui_core::devices::Offer>>,
        pub handle: Cell<u32>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for DeviceRow {
        const NAME: &'static str = "UsbguardGuiDeviceRow";
        type Type = super::DeviceRow;
        type ParentType = adw::ActionRow;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for DeviceRow {}
    impl WidgetImpl for DeviceRow {}
    impl ListBoxRowImpl for DeviceRow {}
    impl PreferencesRowImpl for DeviceRow {}
    impl ActionRowImpl for DeviceRow {}
}

glib::wrapper! {
    pub struct DevicesPage(ObjectSubclass<imp::DevicesPage>)
        @extends adw::Bin, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

glib::wrapper! {
    pub struct DeviceRow(ObjectSubclass<imp::DeviceRow>)
        @extends adw::ActionRow, adw::PreferencesRow, gtk::ListBoxRow, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::Actionable;
}

/// The symbolic icon of a kind of device: core's name, or the one GNOME's icon theme has where it has not that one.
pub fn kind_icon(kind: Kind) -> String {
    match kind {
        Kind::Storage | Kind::Other => "media-removable-symbolic".to_owned(),
        Kind::SmartCard => "auth-smartcard-symbolic".to_owned(),
        _ => format!("{}-symbolic", kind.icon()),
    }
}

/// The names of a row's actions: the window's own names for them, which nothing shows.
const ALLOW: &str = "allow";
const BLOCK: &str = "block";
const ALWAYS: &str = "always";

impl DeviceRow {
    fn new(page: &DevicesPage) -> Self {
        let this: Self = glib::Object::new();
        let imp = this.imp();
        let add = |name: &str, run: fn(&DevicesPage, DeviceHandle)| {
            let action = gio::SimpleAction::new(name, None);
            action.connect_activate(glib::clone!(
                #[weak]
                page,
                #[weak(rename_to = row)]
                this,
                move |_, _| run(&page, DeviceHandle(row.imp().handle.get()))
            ));
            imp.actions.add_action(&action);
        };
        add(ALLOW, |_, handle| act(handle, Action::Allow));
        add(BLOCK, |_, handle| act(handle, Action::Block));
        add(ALWAYS, DevicesPage::ask_always);
        this.insert_action_group("device", Some(&imp.actions));
        let more = more_words();
        imp.more.set_tooltip_text(Some(&more));
        imp.more
            .update_property(&[gtk::accessible::Property::Label(&more)]);
        this
    }

    /// Shows `row`, with what it offers while a device request waits for its password prompt (`busy`) or not.
    fn show(&self, row: &Row, busy: bool) {
        let imp = self.imp();
        imp.handle.set(row.handle.0);
        imp.icon.set_icon_name(Some(&kind_icon(row.kind())));
        self.set_title(&text::row(&RowText::device_title(row)));
        let offer = row.offer(busy);
        // what Allow always would let in is said by the question it asks
        self.set_subtitle(&text::plain(&Message::device_details(row)));

        // the one action the state asks for is the button; the others are in the menu beside it
        let blocked = row.group() == Group::Blocked;
        let (word, name) = if blocked {
            (Fixed::Allow, ALLOW)
        } else {
            (Fixed::Block, BLOCK)
        };
        imp.action.set_label(&text::show_devices(word));
        imp.action.set_action_name(Some(&format!("device.{name}")));
        let menu = gio::Menu::new();
        if offer.always_offered {
            menu.append(
                Some(&text::show_devices(Fixed::AllowAlways)),
                Some(&format!("device.{ALWAYS}")),
            );
        }
        if blocked {
            menu.append(
                Some(&text::show_devices(Fixed::Block)),
                Some(&format!("device.{BLOCK}")),
            );
        }
        imp.more.set_visible(menu.n_items() > 0);
        imp.more.set_menu_model(Some(&menu));
        self.offer(offer);
        self.update_property(&[
            gtk::accessible::Property::Label(&text::plain(&Message::device_accessible(row))),
            gtk::accessible::Property::Description(&row.maker()),
        ]);
    }

    /// Shows what the row offers, as core says of its device.
    fn offer(&self, offer: Offer) {
        let imp = self.imp();
        imp.offer.set(Some(offer));
        for (name, enabled) in [
            (ALLOW, offer.allow),
            (BLOCK, offer.block),
            (ALWAYS, offer.allow_always),
        ] {
            if let Some(action) = imp
                .actions
                .lookup_action(name)
                .and_downcast::<gio::SimpleAction>()
            {
                action.set_enabled(enabled);
            }
        }
    }
}

impl DevicesPage {
    fn set_up(&self) {
        let imp = self.imp();
        imp.busy.set_title(&text::devices(Fixed::WaitingForPrompt));
        imp.empty.set_title(&text::devices(Fixed::NoDevices));
        imp.stack.set_visible_child_name("empty");
    }

    /// How many rows are in the list of the blocked devices, which come first.
    fn blocked_count(&self) -> usize {
        std::iter::successors(self.imp().blocked.first_child(), WidgetExt::next_sibling).count()
    }

    /// The list the row at `at`, counted over both lists, is in, and its place there.
    fn place(&self, at: usize) -> (&gtk::ListBox, i32) {
        let imp = self.imp();
        at.checked_sub(self.blocked_count()).map_or_else(
            || (&*imp.blocked, index(at)),
            |at| (&*imp.allowed, index(at)),
        )
    }

    /// The row at `at`, counted over both lists.
    fn device_row(&self, at: usize) -> Option<DeviceRow> {
        let (list, at) = self.place(at);
        list.row_at_index(at).and_downcast()
    }

    /// The devices now, and the changes from the rows before, in order.
    pub fn show_rows(&self, rows: &[Row], changes: &[Change]) {
        let imp = self.imp();
        for change in changes {
            match *change {
                Change::Remove(at) => {
                    let (list, at) = self.place(at);
                    if let Some(widget) = list.row_at_index(at) {
                        list.remove(&widget);
                    }
                }
                Change::Insert(at) => {
                    if let Some(row) = rows.get(at) {
                        let widget = DeviceRow::new(self);
                        widget.show(row, imp.waiting.get());
                        // core sorts the blocked devices first, so a row's group says its list
                        match row.group() {
                            Group::Blocked => imp.blocked.insert(&widget, index(at)),
                            Group::Allowed => imp
                                .allowed
                                .insert(&widget, index(at.saturating_sub(self.blocked_count()))),
                        }
                    }
                }
                Change::Update(at) => {
                    if let (Some(row), Some(widget)) = (rows.get(at), self.device_row(at)) {
                        widget.show(row, imp.waiting.get());
                    }
                }
            }
        }
        for (group, widget) in [
            (Group::Blocked, &imp.blocked_group),
            (Group::Allowed, &imp.allowed_group),
        ] {
            let title = text::plain(&Message::device_group(group, rows));
            widget.set_title(&glib::markup_escape_text(&title));
            widget.set_visible(group.count(rows) > 0);
        }
        imp.rows.replace(rows.to_vec());
        imp.stack
            .set_visible_child_name(if rows.is_empty() { "empty" } else { "list" });
        // a dialog for a device that is not in the list any more has nothing to act on; the session withdraws its own
        let gone = imp
            .always
            .borrow()
            .as_ref()
            .is_some_and(|open| !rows.iter().any(|row| row.handle == open.handle));
        if gone {
            close(&imp.always);
        }
    }

    /// A device request waits for its password prompt, or no longer does.
    pub fn set_busy(&self, busy: bool) {
        let imp = self.imp();
        imp.waiting.set(busy);
        imp.busy.set_revealed(busy);
        for (at, row) in imp.rows.borrow().iter().enumerate() {
            if let Some(widget) = self.device_row(at) {
                widget.offer(row.offer(busy));
            }
        }
    }

    /// The app is connected to the daemon, or no longer is: without it, Allow always's question has nothing to act on.
    pub fn set_connected(&self, connected: bool) {
        if !connected {
            close(&self.imp().always);
        }
    }

    /// The row of `handle`, as the session sent it last.
    fn row(&self, handle: DeviceHandle) -> Option<Row> {
        self.imp()
            .rows
            .borrow()
            .iter()
            .find(|row| row.handle == handle)
            .cloned()
    }

    /// Shows the device `handle` as the session orders, if it is in the list: `ask` says whether to ask Allow always's
    /// question.
    pub fn show_device(&self, handle: DeviceHandle, ask: DeviceAsk) {
        let imp = self.imp();
        let Some(at) = imp
            .rows
            .borrow()
            .iter()
            .position(|row| row.handle == handle)
        else {
            return;
        };
        if let Some(widget) = self.device_row(at) {
            widget.grab_focus();
        }
        if ask == DeviceAsk::AllowAlways {
            self.ask_always(handle);
        }
    }

    /// Asks Allow always's question for `handle`: which devices the rule lets in, and how many password prompts follow.
    pub fn ask_always(&self, handle: DeviceHandle) {
        let Some(row) = self.row(handle) else {
            return;
        };
        let imp = self.imp();
        close(&imp.always);
        let device = text::row(&RowText::device_in_sentence(row.label()));
        let body = gtk::Label::builder().wrap(true).xalign(0.0).build();
        let only_port = gtk::CheckButton::builder()
            .label(text::show_devices(Fixed::OnlyThisPort))
            .use_underline(true)
            .build();
        let words = move |only: bool| text::plain(&Message::always_question(&row, &device, only));
        body.set_label(&words(false));
        only_port.connect_toggled(glib::clone!(
            #[weak]
            body,
            move |check| body.set_label(&words(check.is_active()))
        ));
        let prompts = gtk::Label::builder()
            .label(text::devices(Fixed::TwoPrompts))
            .wrap(true)
            .xalign(0.0)
            .build();
        prompts.add_css_class("dimmed");
        let extra = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(12)
            .build();
        extra.append(&body);
        extra.append(&only_port);
        extra.append(&prompts);

        let dialog = adw::AlertDialog::new(Some(&text::devices(Fixed::AlwaysTitle)), None);
        dialog.set_extra_child(Some(&extra));
        dialog.add_responses(&[
            ("cancel", &text::show_fixed(app::Fixed::Cancel)),
            ("always", &text::show_devices(Fixed::AlwaysButton)),
        ]);
        dialog.set_response_appearance("always", adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some("always"));
        dialog.set_close_response("cancel");
        let closed = Rc::new(Cell::new(false));
        dialog.connect_response(
            None,
            glib::clone!(
                #[weak(rename_to = page)]
                self,
                #[strong]
                closed,
                move |_, response| {
                    if closed.get() {
                        return;
                    }
                    page.imp().always.take();
                    if response == "always" {
                        act(
                            handle,
                            Action::AllowAlways {
                                only_port: only_port.is_active(),
                            },
                        );
                    }
                }
            ),
        );
        self.open(&imp.always, handle, dialog, closed);
    }

    /// The session's question before a Block that may leave the computer without a keyboard or mouse.
    pub fn ask_lockout(&self, serial: u64, question: &Question) {
        let imp = self.imp();
        crate::question::close(&imp.lockout);
        let page = self.downgrade();
        let open = crate::question::dialog(Asking::Block, serial, question, move || {
            if let Some(page) = page.upgrade() {
                page.imp().lockout.take();
            }
        });
        open.dialog.present(self.root().as_ref());
        imp.lockout.replace(Some(open));
    }

    /// The session withdrew its question before a Block.
    pub fn withdraw_lockout(&self) {
        crate::question::close(&self.imp().lockout);
    }

    /// Presents `dialog` for `handle`, kept in `slot` so that the page can close it.
    fn open(
        &self,
        slot: &RefCell<Option<imp::Open>>,
        handle: DeviceHandle,
        dialog: adw::AlertDialog,
        closed: Rc<Cell<bool>>,
    ) {
        dialog.present(self.root().as_ref());
        slot.replace(Some(imp::Open {
            handle,
            dialog,
            closed,
        }));
    }

    /// What came of an action on `handle`; `row` is the device as it was when it was asked for.
    pub fn finished(&self, handle: DeviceHandle, outcome: &Outcome, row: Option<&Row>) {
        let label = row
            .map(|row| row.label().to_owned())
            .or_else(|| self.row(handle).map(|row| row.label().to_owned()))
            .unwrap_or_default();
        let device = text::row(&RowText::device_in_sentence(&label));
        // a Block that needs confirmation is the session's question, which follows
        if let (Some(message), Some(window)) = (
            Message::device_outcome(&device, outcome),
            self.root().and_downcast::<Window>(),
        ) {
            // what came of it and how it is told are core's
            window.tell(&text::plain(&message), outcome.tone());
        }
    }
}

/// Closes the dialog in `slot`, if one is open, so that it does nothing.
fn close(slot: &RefCell<Option<imp::Open>>) {
    if let Some(open) = slot.take() {
        open.closed.set(true);
        open.dialog.force_close();
    }
}

/// Asks the session for `action` on `handle`.
fn act(handle: DeviceHandle, action: Action) {
    session::with(|session| session.act(handle, action));
}

fn index(at: usize) -> i32 {
    i32::try_from(at).unwrap_or(i32::MAX)
}

#[cfg(test)]
impl DevicesPage {
    /// The rows, in order over both lists.
    fn device_rows(&self) -> Vec<DeviceRow> {
        (0..).map_while(|at| self.device_row(at)).collect()
    }

    /// The titles of the rows on the page, in order.
    pub fn titles(&self) -> Vec<String> {
        self.device_rows()
            .iter()
            .map(|row| row.title().to_string())
            .collect()
    }

    /// How many rows are in each group, the blocked and the allowed, and whether each group shows.
    pub fn groups(&self) -> [(usize, bool); 2] {
        let imp = self.imp();
        let blocked = self.blocked_count();
        [
            (blocked, imp.blocked_group.get_visible()),
            (
                self.device_rows().len() - blocked,
                imp.allowed_group.get_visible(),
            ),
        ]
    }

    /// What each row offers, in order: whether Allow, Block and Allow always take a click, and whether Allow always is
    /// offered and would let in any device of the model.
    pub fn offers(&self) -> Vec<[bool; 5]> {
        self.device_rows()
            .iter()
            .map(|row| {
                let imp = row.imp();
                let enabled = |name| imp.actions.is_action_enabled(name);
                let offer = imp.offer.get().expect("a row that was shown");
                [
                    enabled(ALLOW),
                    enabled(BLOCK),
                    enabled(ALWAYS),
                    offer.always_offered,
                    offer.any_of_model,
                ]
            })
            .collect()
    }

    /// The action each row's button does, and how many its menu has, in order.
    pub fn controls(&self) -> Vec<(String, i32)> {
        self.device_rows()
            .iter()
            .map(|row| {
                let imp = row.imp();
                (
                    imp.action
                        .action_name()
                        .map_or_else(String::new, |name| name.to_string()),
                    imp.more.menu_model().map_or(0, |menu| menu.n_items()),
                )
            })
            .collect()
    }

    /// What Allow always's question says, when it is open.
    pub fn always_says(&self) -> Option<String> {
        let open = self.imp().always.borrow();
        let extra = open.as_ref()?.dialog.extra_child()?;
        extra
            .first_child()
            .and_downcast::<gtk::Label>()
            .map(|label| label.label().to_string())
    }

    /// Whether the busy banner shows, and whether a dialog is open: Allow always's question, the lock-out warning.
    pub fn open_state(&self) -> (bool, bool, bool) {
        let imp = self.imp();
        (
            imp.busy.is_revealed(),
            imp.always.borrow().is_some(),
            imp.lockout.borrow().is_some(),
        )
    }
}
