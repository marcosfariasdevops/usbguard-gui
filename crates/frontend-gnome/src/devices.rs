//! The Devices page (`ui/devices_page.blp`, `ui/device_row.blp`): the connected devices in a boxed list, each with its
//! kind, how it is connected, its port and its state, and Allow, Block and Allow always; the question Allow always asks,
//! the lock-out warning before a Block, and what came of an action. The session decides and acts; the page shows the
//! rows it sends, as they change, and forwards what the user chose.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use adw::subclass::prelude::*;
use gtk::glib;
use usbguard_gui_core::devices::{Action, Change, Kind, Outcome, Row};
use usbguard_gui_core::policy::Scope;
use usbguard_gui_core::text::Message;
use usbguard_gui_core::text::pages::app;
use usbguard_gui_core::text::pages::devices::{Device, Fixed, Page as Devices};
use usbguard_gui_session::{DeviceAsk, DeviceHandle, DeviceTarget};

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
        pub list: TemplateChild<gtk::ListBox>,
        #[template_child]
        pub empty: TemplateChild<adw::StatusPage>,
        /// The rows as the session sent them last, in the list's order.
        pub rows: RefCell<Vec<Row>>,
        /// A device request waits for its password prompt.
        pub waiting: Cell<bool>,
        pub always: RefCell<Option<Open>>,
        pub lockout: RefCell<Option<Open>>,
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
        pub title: TemplateChild<gtk::Label>,
        #[template_child]
        pub maker: TemplateChild<gtk::Label>,
        #[template_child]
        pub details: TemplateChild<gtk::Label>,
        #[template_child]
        pub state_icon: TemplateChild<gtk::Image>,
        #[template_child]
        pub state: TemplateChild<gtk::Label>,
        #[template_child]
        pub any_of_model: TemplateChild<gtk::Label>,
        #[template_child]
        pub allow: TemplateChild<gtk::Button>,
        #[template_child]
        pub block: TemplateChild<gtk::Button>,
        #[template_child]
        pub always: TemplateChild<gtk::Button>,
        pub handle: Cell<u32>,
        pub allowed: Cell<bool>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for DeviceRow {
        const NAME: &'static str = "UsbguardGuiDeviceRow";
        type Type = super::DeviceRow;
        type ParentType = gtk::ListBoxRow;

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
}

glib::wrapper! {
    pub struct DevicesPage(ObjectSubclass<imp::DevicesPage>)
        @extends adw::Bin, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

glib::wrapper! {
    pub struct DeviceRow(ObjectSubclass<imp::DeviceRow>)
        @extends gtk::ListBoxRow, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::Actionable;
}

/// How a sentence names a device with this label.
fn device_name(label: &str) -> String {
    if label.is_empty() {
        text::plain(&Message::DeviceWithoutName)
    } else {
        label.to_owned()
    }
}

/// The symbolic icon of a kind of device: core's name, or the one GNOME's icon theme has where it has not that one.
pub fn kind_icon(kind: Kind) -> String {
    match kind {
        Kind::Storage | Kind::Other => "media-removable-symbolic".to_owned(),
        Kind::SmartCard => "auth-smartcard-symbolic".to_owned(),
        _ => format!("{}-symbolic", kind.icon()),
    }
}

/// The icon of a device's state, which its words go with: the state is never told by the icon alone.
const fn state_icon(state: DeviceTarget) -> (&'static str, Option<&'static str>) {
    match state {
        DeviceTarget::Allow => ("object-select-symbolic", Some("success")),
        DeviceTarget::Block => ("system-lock-screen-symbolic", None),
        DeviceTarget::Reject => ("dialog-error-symbolic", Some("error")),
    }
}

impl DeviceRow {
    fn new(page: &DevicesPage) -> Self {
        let this: Self = glib::Object::new();
        let imp = this.imp();
        imp.allow.set_label(&text::show_devices(Fixed::Allow));
        imp.block.set_label(&text::show_devices(Fixed::Block));
        imp.always
            .set_label(&text::show_devices(Fixed::AllowAlways));
        let handle = |button: &gtk::Button| {
            button
                .ancestor(Self::static_type())
                .and_downcast::<Self>()
                .map(|row| DeviceHandle(row.imp().handle.get()))
        };
        imp.allow.connect_clicked(move |button| {
            if let Some(handle) = handle(button) {
                act(handle, Action::Allow, false);
            }
        });
        imp.block.connect_clicked(move |button| {
            if let Some(handle) = handle(button) {
                act(handle, Action::Block, false);
            }
        });
        imp.always.connect_clicked(glib::clone!(
            #[weak]
            page,
            move |button| {
                if let Some(handle) = handle(button) {
                    page.ask_always(handle);
                }
            }
        ));
        this
    }

    /// Shows `row`.
    fn show(&self, row: &Row) {
        let imp = self.imp();
        imp.handle.set(row.handle.0);
        imp.allowed.set(row.state == DeviceTarget::Allow);
        let kind = row.kinds.first().copied().unwrap_or(Kind::Other);
        imp.icon.set_icon_name(Some(&kind_icon(kind)));
        let title = if row.unreadable {
            text::devices(Fixed::UnreadableDevice)
        } else if row.label().is_empty() {
            text::devices(Fixed::UnnamedDevice)
        } else {
            row.label().to_owned()
        };
        imp.title.set_label(&title);
        let maker = [row.vendor.as_str(), row.product.as_str()]
            .iter()
            .filter(|part| !part.is_empty())
            .copied()
            .collect::<Vec<_>>()
            .join(" ");
        let second = if row.unreadable {
            row.name.clone()
        } else if maker.is_empty() {
            row.id.clone()
        } else {
            text::devices_page(Devices::MakerAndId {
                maker: maker.clone(),
                id: row.id.clone(),
            })
        };
        imp.maker.set_label(&second);
        imp.maker.set_visible(!second.is_empty());
        let kinds = text::plain(&Message::DeviceKinds {
            kind,
            also: row.kinds.iter().skip(1).copied().collect(),
        });
        let link = Message::link(&row.link).map_or_else(String::new, |link| text::plain(&link));
        imp.details
            .set_label(&text::devices_page(Devices::KindLinkPort {
                kind: kinds.clone(),
                link: link.clone(),
                port: row.port.clone(),
            }));
        let (icon, style) = state_icon(row.state);
        imp.state_icon.set_icon_name(Some(icon));
        imp.state_icon.set_css_classes(style.as_slice());
        let state = text::plain(&Message::DeviceState(row.state));
        imp.state.set_label(&state);
        imp.any_of_model
            .set_label(&text::devices(Fixed::AnyOfModel));
        imp.any_of_model
            .set_visible(!row.unreadable && row.scope == Scope::AnyOfModel);
        // a rule cannot be written from a description that cannot be read
        imp.always.set_visible(!row.unreadable);
        self.update_property(&[
            gtk::accessible::Property::Label(&text::devices_page(Devices::DeviceAccessible(
                Box::new(Device {
                    name: title,
                    kind: kinds,
                    link,
                    port: row.port.clone(),
                    state,
                }),
            ))),
            gtk::accessible::Property::Description(&maker),
        ]);
    }

    /// Whether the buttons take a click: not while a request waits for its password prompt.
    fn set_waiting(&self, waiting: bool) {
        let imp = self.imp();
        imp.allow.set_sensitive(!waiting && !imp.allowed.get());
        imp.block.set_sensitive(!waiting);
        imp.always.set_sensitive(!waiting);
    }
}

impl DevicesPage {
    fn set_up(&self) {
        let imp = self.imp();
        imp.busy.set_title(&text::devices(Fixed::WaitingForPrompt));
        imp.empty.set_title(&text::devices(Fixed::NoDevices));
        imp.stack.set_visible_child_name("empty");
    }

    /// The devices now, and the changes from the rows before, in order.
    pub fn show_rows(&self, rows: &[Row], changes: &[Change]) {
        let imp = self.imp();
        for change in changes {
            match *change {
                Change::Remove(at) => {
                    if let Some(widget) = imp.list.row_at_index(index(at)) {
                        imp.list.remove(&widget);
                    }
                }
                Change::Insert(at) => {
                    if let Some(row) = rows.get(at) {
                        let widget = DeviceRow::new(self);
                        widget.show(row);
                        widget.set_waiting(imp.waiting.get());
                        imp.list.insert(&widget, index(at));
                    }
                }
                Change::Update(at) => {
                    if let (Some(row), Some(widget)) = (
                        rows.get(at),
                        imp.list.row_at_index(index(at)).and_downcast::<DeviceRow>(),
                    ) {
                        widget.show(row);
                        widget.set_waiting(imp.waiting.get());
                    }
                }
            }
        }
        imp.rows.replace(rows.to_vec());
        imp.stack
            .set_visible_child_name(if rows.is_empty() { "empty" } else { "list" });
        // a dialog for a device that is not in the list any more has nothing to act on
        for open in [&imp.always, &imp.lockout] {
            let gone = open
                .borrow()
                .as_ref()
                .is_some_and(|open| !rows.iter().any(|row| row.handle == open.handle));
            if gone {
                close(open);
            }
        }
    }

    /// A device request waits for its password prompt, or no longer does.
    /// The rows as the session sent them last.
    pub fn rows(&self) -> Vec<Row> {
        self.imp().rows.borrow().clone()
    }

    pub fn set_busy(&self, busy: bool) {
        let imp = self.imp();
        imp.waiting.set(busy);
        imp.busy.set_revealed(busy);
        let mut child = imp.list.first_child();
        while let Some(widget) = child {
            if let Some(row) = widget.downcast_ref::<DeviceRow>() {
                row.set_waiting(busy);
            }
            child = widget.next_sibling();
        }
    }

    /// The app is connected to the daemon, or no longer is: without it, an open question has nothing to act on.
    pub fn set_connected(&self, connected: bool) {
        if !connected {
            let imp = self.imp();
            close(&imp.always);
            close(&imp.lockout);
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

    /// Shows the device `handle` as the session orders: `ask` says whether to ask Allow always's question. Answers
    /// whether the device is in the list.
    pub fn show_device(&self, handle: DeviceHandle, ask: DeviceAsk) -> bool {
        let imp = self.imp();
        let Some(at) = imp
            .rows
            .borrow()
            .iter()
            .position(|row| row.handle == handle)
        else {
            return false;
        };
        if let Some(widget) = imp.list.row_at_index(index(at)) {
            widget.grab_focus();
        }
        if ask == DeviceAsk::AllowAlways {
            self.ask_always(handle);
        }
        true
    }

    /// Asks Allow always's question for `handle`: which devices the rule lets in, and how many password prompts follow.
    pub fn ask_always(&self, handle: DeviceHandle) {
        let Some(row) = self.row(handle) else {
            return;
        };
        let imp = self.imp();
        close(&imp.always);
        let device = device_name(row.label());
        let any_of_model = row.scope == Scope::AnyOfModel;
        let body = gtk::Label::builder().wrap(true).xalign(0.0).build();
        let only_port = gtk::CheckButton::builder()
            .label(text::show_devices(Fixed::OnlyThisPort))
            .use_underline(true)
            .build();
        let words = {
            let device = device.clone();
            let port = row.port.clone();
            move |only: bool| {
                text::devices_page(if only {
                    Devices::AlwaysOnlyPort {
                        device: device.clone(),
                        port: port.clone(),
                    }
                } else if any_of_model {
                    Devices::AlwaysAnyOfModel {
                        device: device.clone(),
                    }
                } else {
                    Devices::AlwaysAnyPort {
                        device: device.clone(),
                    }
                })
            }
        };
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
                            false,
                        );
                    }
                }
            ),
        );
        self.open(&imp.always, handle, dialog, closed);
    }

    /// Asks before a Block that may leave the computer without a keyboard or mouse.
    fn ask_lockout(&self, handle: DeviceHandle, device: &str, outcome: &Outcome) {
        let Outcome::NeedsConfirmation { lockout, names } = outcome else {
            return;
        };
        let imp = self.imp();
        close(&imp.lockout);
        let dialog = adw::AlertDialog::new(
            Some(&text::plain(&Message::LockoutBlockTitle(lockout.certainty))),
            Some(&text::plain(&Message::LockoutBlock {
                certainty: lockout.certainty,
                device: device.to_owned(),
                names: names.clone(),
            })),
        );
        dialog.add_responses(&[
            ("cancel", &text::show_fixed(app::Fixed::Cancel)),
            ("block", &text::show_devices(Fixed::BlockAnyway)),
        ]);
        dialog.set_response_appearance("block", adw::ResponseAppearance::Destructive);
        dialog.set_default_response(Some("cancel"));
        dialog.set_close_response("cancel");
        let device = device.to_owned();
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
                    page.imp().lockout.take();
                    if response == "block" {
                        act(handle, Action::Block, true);
                    } else {
                        page.say(&text::devices_page(Devices::NotBlocked {
                            device: device.clone(),
                        }));
                    }
                }
            ),
        );
        self.open(&imp.lockout, handle, dialog, closed);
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
        let device = device_name(&label);
        match outcome {
            Outcome::NeedsConfirmation { .. } => self.ask_lockout(handle, &device, outcome),
            Outcome::Failed { .. } => {
                if let Some(message) = Message::device_outcome(&device, outcome) {
                    self.alert(&text::plain(&message));
                }
            }
            _ => {
                if let Some(message) = Message::device_outcome(&device, outcome) {
                    self.say(&text::plain(&message));
                }
            }
        }
    }

    fn say(&self, words: &str) {
        if let Some(window) = self.root().and_downcast::<Window>() {
            window.toast(words);
        }
    }

    fn alert(&self, words: &str) {
        if let Some(window) = self.root().and_downcast::<Window>() {
            window.alert(words);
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

/// Asks the session for `action` on `handle`; `confirmed`: the user has seen the lock-out warning.
fn act(handle: DeviceHandle, action: Action, confirmed: bool) {
    session::with(|session| session.act(handle, action, confirmed));
}

fn index(at: usize) -> i32 {
    i32::try_from(at).unwrap_or(i32::MAX)
}

#[cfg(test)]
impl DevicesPage {
    /// The titles of the rows on the list, in order.
    pub fn titles(&self) -> Vec<String> {
        let mut titles = Vec::new();
        let mut child = self.imp().list.first_child();
        while let Some(widget) = child {
            if let Some(row) = widget.downcast_ref::<DeviceRow>() {
                titles.push(row.imp().title.label().to_string());
            }
            child = widget.next_sibling();
        }
        titles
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
