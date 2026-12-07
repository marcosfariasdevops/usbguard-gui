//! The Ports page (`ui/ports_page.blp`), at parity with the KDE page: the computer's USB ports as the firmware places them
//! (ADR 0013), drawn around an outline of the computer, with the rest listed or shown as a tree; what is in each port
//! and whether it is allowed, in words and an icon; the user's corrections to a port and the port layouts (ADR 0016);
//! and the rule templates for a port, written into the active preset. Where each port goes, its words and what a
//! template writes are core's and the session's; the page draws what they hand it and forwards each change.

use std::cell::{Cell, RefCell};

use adw::prelude::*;
use adw::subclass::prelude::*;
use gtk::{gio, glib};
use usbguard_gui_core::devices::Action;
use usbguard_gui_core::editor;
use usbguard_gui_core::ports::templates::{Choice, Kind};
use usbguard_gui_core::ports::{Entry, Line, Plugged, PortId, Side, Status};
use usbguard_gui_core::text::pages::{self, Page, app, ports_settings as ps};
use usbguard_gui_core::text::{Message, port_text};
use usbguard_gui_session::{
    Answer, DeviceChoice, DeviceHandle, DeviceTarget, LayoutForm, PortCorrection, PortsView,
    Problem, Session,
};

use crate::session;
use crate::text;
use crate::window::Window;

mod imp {
    use std::cell::{Cell, RefCell};

    use adw::subclass::prelude::*;
    use gtk::glib;
    use usbguard_gui_session::PortsView;

    #[derive(Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/marcosfarias/UsbguardGui/Gnome/ports_page.ui")]
    pub struct PortsPage {
        #[template_child]
        pub problem: TemplateChild<adw::Banner>,
        #[template_child]
        pub stack: TemplateChild<gtk::Stack>,
        #[template_child]
        pub no_ports: TemplateChild<adw::StatusPage>,
        #[template_child]
        pub layout_label: TemplateChild<gtk::Label>,
        #[template_child]
        pub layouts: TemplateChild<gtk::DropDown>,
        #[template_child]
        pub new_layout: TemplateChild<gtk::Button>,
        #[template_child]
        pub menu: TemplateChild<gtk::MenuButton>,
        #[template_child]
        pub outline: TemplateChild<gtk::Grid>,
        #[template_child]
        pub back: TemplateChild<gtk::Box>,
        #[template_child]
        pub left: TemplateChild<gtk::Box>,
        #[template_child]
        pub right: TemplateChild<gtk::Box>,
        #[template_child]
        pub front: TemplateChild<gtk::Box>,
        #[template_child]
        pub computer: TemplateChild<gtk::Label>,
        #[template_child]
        pub others_group: TemplateChild<adw::PreferencesGroup>,
        #[template_child]
        pub not_placed: TemplateChild<gtk::Label>,
        #[template_child]
        pub others: TemplateChild<gtk::ListBox>,
        #[template_child]
        pub dock_group: TemplateChild<adw::PreferencesGroup>,
        #[template_child]
        pub dock: TemplateChild<gtk::ListBox>,
        #[template_child]
        pub hidden: TemplateChild<gtk::Label>,
        #[template_child]
        pub tree: TemplateChild<gtk::Box>,
        /// The ports and layouts as the session sent them last, with what each port's dialog says.
        pub view: RefCell<Option<PortsView>>,
        pub tree_shown: Cell<bool>,
        /// The port dialog, while it is open.
        pub open: RefCell<Option<super::PortDialog>>,
        /// The tag of the template edit that waits for its answer.
        pub waiting: Cell<Option<u64>>,
        /// The last template asked for, to send again once the lock-out warning is confirmed.
        pub asked: RefCell<Option<super::Choice>>,
        /// A device request waits for its password prompt.
        pub busy: Cell<bool>,
        /// The page's own actions, the menu's.
        pub actions: RefCell<Option<gtk::gio::SimpleActionGroup>>,
        /// The layout list is being set from the session's values, not by the user.
        pub showing: Cell<bool>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for PortsPage {
        const NAME: &'static str = "UsbguardGuiPortsPage";
        type Type = super::PortsPage;
        type ParentType = adw::Bin;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for PortsPage {
        fn constructed(&self) {
            self.parent_constructed();
            self.obj().set_up();
        }
    }

    impl WidgetImpl for PortsPage {}
    impl BinImpl for PortsPage {}
}

glib::wrapper! {
    pub struct PortsPage(ObjectSubclass<imp::PortsPage>)
        @extends adw::Bin, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

/// What the port dialog keeps of its widgets, to show the port again as it changes.
pub struct PortDialog {
    dialog: adw::PreferencesDialog,
    id: String,
    name: adw::EntryRow,
    /// The name the field showed last, so a name being typed is not overwritten.
    shown_name: RefCell<String>,
    side: adw::ComboRow,
    earlier: gtk::Button,
    later: gtk::Button,
    hide: adw::SwitchRow,
    reset: adw::ButtonRow,
    template: gtk::Box,
    devices: gtk::Box,
    rules: gtk::Box,
    showing: Cell<bool>,
}

impl PortDialog {
    /// The dialog's controls for the port `id`, empty until the page shows the port in them.
    fn build(id: &str) -> Self {
        let dialog = adw::PreferencesDialog::new();
        let page = adw::PreferencesPage::new();
        dialog.add(&page);

        let port = adw::PreferencesGroup::new();
        let name = adw::EntryRow::builder()
            .title(words(ps::Fixed::NameLabel))
            .show_apply_button(true)
            .build();
        name.upcast_ref::<gtk::Widget>()
            .update_property(&[gtk::accessible::Property::Label(&words(ps::Fixed::Name))]);
        let side = adw::ComboRow::builder()
            .title(words(ps::Fixed::SideLabel))
            .build();
        side.upcast_ref::<gtk::Widget>()
            .update_property(&[gtk::accessible::Property::Label(&words(ps::Fixed::Side))]);
        let along = adw::ActionRow::builder()
            .title(words(ps::Fixed::PlaceAlong))
            .build();
        let earlier = gtk::Button::builder().valign(gtk::Align::Center).build();
        let later = gtk::Button::builder().valign(gtk::Align::Center).build();
        along.add_suffix(&earlier);
        along.add_suffix(&later);
        let hide = adw::SwitchRow::builder()
            .title(show_words(ps::Fixed::HidePort))
            .subtitle(glib::markup_escape_text(&words(ps::Fixed::HidePortHint)))
            .use_underline(true)
            .build();
        let reset = adw::ButtonRow::builder()
            .title(show_words(ps::Fixed::ResetPort))
            .use_underline(true)
            .build();
        port.add(&name);
        port.add(&side);
        port.add(&along);
        port.add(&hide);
        port.add(&reset);
        page.add(&port);

        let group = |title: ps::Fixed| {
            let group = adw::PreferencesGroup::builder()
                .title(glib::markup_escape_text(&words(title)))
                .build();
            let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
            group.add(&content);
            page.add(&group);
            content
        };
        Self {
            template: group(ps::Fixed::RuleTemplate),
            devices: group(ps::Fixed::Devices),
            rules: group(ps::Fixed::RulesForPort),
            dialog,
            id: id.to_owned(),
            name,
            shown_name: RefCell::new(String::new()),
            side,
            earlier,
            later,
            hide,
            reset,
            showing: Cell::new(false),
        }
    }
}

/// What a device in a port can be asked for from the port dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PortDeviceAction {
    Allow,
    Block,
    AllowAlways,
}

/// The sides as the side list offers them, after the firmware's own.
const SIDES: [Side; 4] = [Side::Left, Side::Right, Side::Back, Side::Front];

fn words(fixed: ps::Fixed) -> String {
    text::plain(&Message::Fixed(pages::Fixed::PortsSettings(fixed)))
}

/// A word with its mnemonic, for a button or a dialog's response.
fn show_words(fixed: ps::Fixed) -> String {
    text::show(&Message::Fixed(pages::Fixed::PortsSettings(fixed)))
}

fn page_words(page: ps::Page) -> String {
    text::page(Page::PortsSettings(page))
}

fn count(value: usize) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}

/// The symbolic icon for what is in a port, taken together, which its words go with: the state is never told by the
/// icon alone.
const fn status_icon(status: Status) -> &'static str {
    match status {
        Status::Allowed => "object-select-symbolic",
        Status::Blocked => "system-lock-screen-symbolic",
        Status::Empty => "media-removable-symbolic",
        Status::Unknown => "dialog-question-symbolic",
    }
}

/// The icon for a device in a port, by what the daemon does with it.
const fn device_icon(state: Option<DeviceTarget>) -> &'static str {
    match state {
        Some(DeviceTarget::Allow) => "object-select-symbolic",
        Some(DeviceTarget::Block | DeviceTarget::Reject) => "system-lock-screen-symbolic",
        None => "dialog-question-symbolic",
    }
}

/// A button with an icon and a label under it, for a port on the outline.
fn port_button(entry: &Entry) -> gtk::Button {
    let image = gtk::Image::from_icon_name(status_icon(entry.status));
    image.set_icon_size(gtk::IconSize::Large);
    image.set_accessible_role(gtk::AccessibleRole::Presentation);
    if entry.status == Status::Empty {
        image.add_css_class("dimmed");
    }
    let label = gtk::Label::builder()
        .label(port_text::port_button(entry))
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .max_width_chars(14)
        .build();
    let content = gtk::Box::new(gtk::Orientation::Vertical, 6);
    content.append(&image);
    content.append(&label);
    let button = gtk::Button::builder().child(&content).build();
    button.set_tooltip_text(Some(&text::plain(&Message::port_tooltip(entry))));
    button.update_property(&[
        gtk::accessible::Property::Label(&text::plain(&Message::port_accessible(entry))),
        gtk::accessible::Property::Description(&text::plain(&Message::PortStatus(entry.status))),
    ]);
    button
}

/// A port as a row of a list, `depth` steps in below its controller.
fn port_row(entry: &Entry, depth: usize) -> adw::ActionRow {
    let row = adw::ActionRow::builder()
        .title(port_text::port_contents(entry))
        .subtitle(text::plain(&Message::port_facts(entry)))
        .use_markup(false)
        .activatable(true)
        .build();
    let image = gtk::Image::from_icon_name(status_icon(entry.status));
    image.set_accessible_role(gtk::AccessibleRole::Presentation);
    image.set_margin_start(i32::try_from(depth * 24).unwrap_or_default());
    if entry.status == Status::Empty {
        image.add_css_class("dimmed");
    }
    row.add_prefix(&image);
    row.upcast_ref::<gtk::Widget>()
        .update_property(&[gtk::accessible::Property::Label(&text::plain(
            &Message::port_accessible(entry),
        ))]);
    row
}

fn clear(container: &gtk::Box) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }
}

fn clear_list(list: &gtk::ListBox) {
    list.remove_all();
}

fn wrapped(words: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(words)
        .wrap(true)
        .xalign(0.0)
        .build()
}

impl PortsPage {
    fn set_up(&self) {
        let imp = self.imp();
        imp.no_ports.set_title(&words(ps::Fixed::NoPorts));
        imp.no_ports
            .set_description(Some(&glib::markup_escape_text(&words(
                ps::Fixed::NoPortsExplained,
            ))));
        imp.layout_label.set_label(&words(ps::Fixed::Layout));
        imp.layouts
            .update_property(&[gtk::accessible::Property::Label(&words(
                ps::Fixed::PortLayout,
            ))]);
        let new_layout = words(ps::Fixed::NewLayout);
        imp.new_layout.set_tooltip_text(Some(&new_layout));
        imp.new_layout
            .update_property(&[gtk::accessible::Property::Label(&new_layout)]);
        imp.computer.set_label(&words(ps::Fixed::ThisComputer));
        imp.dock_group
            .set_title(&glib::markup_escape_text(&words(ps::Fixed::OnHubPorts)));
        imp.not_placed.set_label(&words(ps::Fixed::NotPlaced));

        let actions = gio::SimpleActionGroup::new();
        let tree = gio::SimpleAction::new_stateful("tree", None, &false.to_variant());
        tree.connect_activate(glib::clone!(
            #[weak(rename_to = page)]
            self,
            move |action, _| {
                let shown = !page.imp().tree_shown.get();
                page.imp().tree_shown.set(shown);
                action.set_state(&shown.to_variant());
                page.show();
            }
        ));
        actions.add_action(&tree);
        let simple = |name: &str, run: fn(&Self)| {
            let action = gio::SimpleAction::new(name, None);
            action.connect_activate(glib::clone!(
                #[weak(rename_to = page)]
                self,
                move |_, _| run(&page)
            ));
            actions.add_action(&action);
        };
        simple("new-layout", |page| page.ask_layout(LayoutMode::New));
        simple("duplicate-layout", |page| {
            page.ask_layout(LayoutMode::Duplicate);
        });
        simple("rename-layout", |page| page.ask_layout(LayoutMode::Rename));
        simple("delete-layout", Self::ask_delete_layout);
        simple("reset-all", |_| correct(PortCorrection::Reset(None)));
        simple("refresh", |_| session::with(Session::refresh_ports));
        self.insert_action_group("ports", Some(&actions));
        imp.actions.replace(Some(actions));

        let menu = gio::Menu::new();
        let view = gio::Menu::new();
        view.append(Some(&show_words(ps::Fixed::ShowAsTree)), Some("ports.tree"));
        menu.append_section(None, &view);
        let layouts = gio::Menu::new();
        for (fixed, action) in [
            (ps::Fixed::NewLayout, "ports.new-layout"),
            (ps::Fixed::DuplicateLayout, "ports.duplicate-layout"),
            (ps::Fixed::RenameLayout, "ports.rename-layout"),
            (ps::Fixed::DeleteLayout, "ports.delete-layout"),
        ] {
            layouts.append(Some(&show_words(fixed)), Some(action));
        }
        menu.append_section(None, &layouts);
        let more = gio::Menu::new();
        more.append(
            Some(&show_words(ps::Fixed::ResetAll)),
            Some("ports.reset-all"),
        );
        more.append(Some(&show_words(ps::Fixed::Refresh)), Some("ports.refresh"));
        menu.append_section(None, &more);
        imp.menu.set_menu_model(Some(&menu));
        imp.menu
            .set_tooltip_text(Some(&text::app(app::Fixed::MainMenu)));

        imp.new_layout.set_action_name(Some("ports.new-layout"));
        imp.layouts.connect_selected_notify(glib::clone!(
            #[weak(rename_to = page)]
            self,
            move |list| {
                let has = page
                    .imp()
                    .view
                    .borrow()
                    .as_ref()
                    .is_some_and(|view| view.layouts.has_layout());
                if !page.imp().showing.get() && has {
                    let index = usize::try_from(list.selected()).unwrap_or_default();
                    correct(PortCorrection::SwitchLayout(index));
                }
            }
        ));
        for list in [&imp.others, &imp.dock] {
            list.connect_row_activated(glib::clone!(
                #[weak(rename_to = page)]
                self,
                move |_, row| page.open_row(row)
            ));
        }
        self.show();
    }

    /// The ports and layouts, as the session read them again.
    pub fn show_ports(&self, view: &PortsView) {
        self.imp().view.replace(Some(view.clone()));
        self.show();
    }

    /// A device request waits for its password prompt, or no longer does.
    pub fn set_busy(&self, busy: bool) {
        self.imp().busy.set(busy);
        self.refresh_dialog();
    }

    /// The layouts' display names, the active one and its name; `None` before the first reading.
    fn layouts_now(&self) -> Option<(Vec<String>, Option<usize>, String)> {
        let view = self.imp().view.borrow();
        let layouts = &view.as_ref()?.layouts;
        Some((
            layouts.names().map(port_text::layout_name).collect(),
            layouts.active_index(),
            layouts
                .current()
                .map_or_else(String::new, |layout| port_text::layout_name(&layout.name)),
        ))
    }

    /// Shows the ports and layouts as the session sent them last.
    fn show(&self) {
        let imp = self.imp();
        let view = imp.view.borrow().clone();
        let outline = view.as_ref().map_or_default(|view| view.outline.clone());
        let problem = view.as_ref().and_then(|view| view.problem.clone());
        imp.problem.set_title(
            &problem.map_or_default(|detail| page_words(ps::Page::PortsNotSaved { detail })),
        );
        imp.problem
            .set_revealed(view.as_ref().is_some_and(|view| view.problem.is_some()));
        if outline.tree.is_empty() {
            imp.stack.set_visible_child_name("none");
        } else {
            imp.stack.set_visible_child_name("ports");
        }
        self.show_layouts();
        let tree_shown = imp.tree_shown.get();
        let placed = outline.placed();

        for (side, container) in [
            (Side::Back, &imp.back),
            (Side::Left, &imp.left),
            (Side::Right, &imp.right),
            (Side::Front, &imp.front),
        ] {
            clear(container);
            container.update_property(&[gtk::accessible::Property::Label(&text::plain(
                &Message::PortSide(side),
            ))]);
            let ports = outline
                .sides
                .iter()
                .find(|(at, _)| *at == side)
                .map_or_default(|(_, ports)| ports.as_slice());
            for entry in ports {
                let button = port_button(entry);
                let id = entry.port.id.as_str().to_owned();
                button.connect_clicked(glib::clone!(
                    #[weak(rename_to = page)]
                    self,
                    move |_| page.open_port(&id)
                ));
                container.append(&button);
            }
        }
        imp.outline.set_visible(placed && !tree_shown);

        clear_list(&imp.others);
        for entry in &outline.unplaced {
            imp.others.append(&port_row(entry, 0));
        }
        imp.others_group
            .set_title(&glib::markup_escape_text(&words(if placed {
                ps::Fixed::OtherPorts
            } else {
                ps::Fixed::Ports
            })));
        imp.not_placed.set_visible(!placed);
        imp.others_group
            .set_visible(!tree_shown && !outline.unplaced.is_empty());
        clear_list(&imp.dock);
        for entry in &outline.docked {
            imp.dock.append(&port_row(entry, 0));
        }
        imp.dock_group
            .set_visible(!tree_shown && !outline.docked.is_empty());
        imp.hidden.set_label(&page_words(ps::Page::HiddenPorts {
            count: count(outline.hidden),
        }));
        imp.hidden.set_visible(!tree_shown && outline.hidden > 0);

        clear(&imp.tree);
        if tree_shown {
            self.show_tree(&outline.tree);
        }
        imp.tree.set_visible(tree_shown);
        self.refresh_dialog();
    }

    /// Every port, below its controller and its hub.
    fn show_tree(&self, lines: &[Line]) {
        let imp = self.imp();
        let mut list: Option<gtk::ListBox> = None;
        for line in lines {
            match line {
                Line::Controller(place) => {
                    let group = adw::PreferencesGroup::builder()
                        .title(glib::markup_escape_text(&text::plain(
                            &Message::port_controller(place),
                        )))
                        .build();
                    let rows = gtk::ListBox::builder()
                        .selection_mode(gtk::SelectionMode::None)
                        .css_classes(["boxed-list"])
                        .build();
                    rows.connect_row_activated(glib::clone!(
                        #[weak(rename_to = page)]
                        self,
                        move |_, row| page.open_row(row)
                    ));
                    group.add(&rows);
                    imp.tree.append(&group);
                    list = Some(rows);
                }
                Line::Port { depth, entry } => {
                    if let Some(list) = &list {
                        let row = port_row(entry, depth.saturating_sub(1));
                        row.set_widget_name(entry.port.id.as_str());
                        list.append(&row);
                    }
                }
            }
        }
    }

    fn show_layouts(&self) {
        let imp = self.imp();
        let layouts = imp
            .view
            .borrow()
            .as_ref()
            .map_or_default(|view| view.layouts.clone());
        // whether there is a layout to switch from, duplicate, rename or delete is core's
        let has_layout = layouts.has_layout();
        imp.showing.set(true);
        let shown = port_text::layout_choices(&layouts);
        let strings: Vec<&str> = shown.iter().map(String::as_str).collect();
        imp.layouts.set_model(Some(&gtk::StringList::new(&strings)));
        imp.layouts.set_selected(
            u32::try_from(layouts.active_index().unwrap_or_default()).unwrap_or_default(),
        );
        imp.layouts.set_sensitive(has_layout);
        imp.showing.set(false);
        let group = imp.actions.borrow().clone();
        let corrected = imp
            .view
            .borrow()
            .as_ref()
            .is_some_and(|view| view.outline.corrected());
        if let Some(group) = group {
            for (name, enabled) in [
                ("duplicate-layout", has_layout),
                ("rename-layout", has_layout),
                ("delete-layout", has_layout),
                ("reset-all", corrected),
            ] {
                if let Some(action) = group
                    .lookup_action(name)
                    .and_downcast::<gio::SimpleAction>()
                {
                    action.set_enabled(enabled);
                }
            }
        }
    }

    /// The port a list row shows.
    fn open_row(&self, row: &gtk::ListBoxRow) {
        let imp = self.imp();
        let id = {
            let view = imp.view.borrow();
            let Some(outline) = view.as_ref().map(|view| &view.outline) else {
                return;
            };
            let at = usize::try_from(row.index()).unwrap_or_default();
            if row.parent().as_ref() == Some(imp.others.upcast_ref::<gtk::Widget>()) {
                outline
                    .unplaced
                    .get(at)
                    .map(|entry| entry.port.id.as_str().to_owned())
            } else if row.parent().as_ref() == Some(imp.dock.upcast_ref::<gtk::Widget>()) {
                outline
                    .docked
                    .get(at)
                    .map(|entry| entry.port.id.as_str().to_owned())
            } else {
                Some(row.widget_name().to_string())
            }
        };
        if let Some(id) = id {
            self.open_port(&id);
        }
    }

    /// The entry of the port `id` as the outline has it now.
    fn entry(&self, id: &str) -> Option<Entry> {
        self.imp()
            .view
            .borrow()
            .as_ref()
            .and_then(|view| view.outline.entry(id).cloned())
    }

    /// Opens the dialog for the port `id`: its corrections, its template, what is in it and the rules that name it.
    fn open_port(&self, id: &str) {
        let imp = self.imp();
        if let Some(open) = imp.open.take() {
            open.dialog.force_close();
        }
        let open = PortDialog::build(id);
        self.wire(&open);
        let dialog = open.dialog.clone();
        imp.open.replace(Some(open));
        self.refresh_dialog();
        dialog.present(self.root().as_ref());
    }

    /// Hands each correction the port dialog's controls make to the session.
    fn wire(&self, open: &PortDialog) {
        let owned = open.id.clone();
        let port_id = move || PortId::from_string(owned.clone());
        open.name.connect_apply(glib::clone!(
            #[strong]
            port_id,
            move |row| correct(PortCorrection::Rename {
                id: port_id(),
                name: row.text().to_string(),
            })
        ));
        open.side.connect_selected_notify(glib::clone!(
            #[weak(rename_to = page)]
            self,
            #[strong]
            port_id,
            move |row| {
                if page.dialog_showing() {
                    return;
                }
                let side = usize::try_from(row.selected())
                    .ok()
                    .and_then(|at| at.checked_sub(1))
                    .and_then(|at| SIDES.get(at).copied());
                correct(PortCorrection::Place {
                    id: port_id(),
                    side,
                });
            }
        ));
        for (button, step) in [(&open.earlier, -1), (&open.later, 1)] {
            button.connect_clicked(glib::clone!(
                #[strong]
                port_id,
                move |_| correct(PortCorrection::Move {
                    id: port_id(),
                    step
                })
            ));
        }
        open.hide.connect_active_notify(glib::clone!(
            #[weak(rename_to = page)]
            self,
            #[strong]
            port_id,
            move |row| {
                if !page.dialog_showing() {
                    correct(PortCorrection::Hide {
                        id: port_id(),
                        hidden: row.is_active(),
                    });
                }
            }
        ));
        open.reset.connect_activated(glib::clone!(
            #[strong]
            port_id,
            move |_| correct(PortCorrection::Reset(Some(port_id())))
        ));
        // a name still being typed is kept when the dialog closes
        open.dialog.connect_closed(glib::clone!(
            #[weak(rename_to = page)]
            self,
            move |_| {
                if let Some(open) = page.imp().open.take() {
                    let typed = open.name.text().to_string();
                    if typed != *open.shown_name.borrow() {
                        correct(PortCorrection::Rename {
                            id: PortId::from_string(open.id.clone()),
                            name: typed,
                        });
                    }
                }
            }
        ));
    }

    fn dialog_showing(&self) -> bool {
        self.imp()
            .open
            .borrow()
            .as_ref()
            .is_some_and(|open| open.showing.get())
    }

    /// Shows the open dialog's port as it is now; closes the dialog when the port is gone.
    fn refresh_dialog(&self) {
        let imp = self.imp();
        let Some(id) = imp.open.borrow().as_ref().map(|open| open.id.clone()) else {
            return;
        };
        let Some(entry) = self.entry(&id) else {
            if let Some(open) = imp.open.take() {
                open.dialog.force_close();
            }
            return;
        };
        let side_names: Vec<String> = SIDES
            .iter()
            .map(|side| text::plain(&Message::PortSide(*side)))
            .collect();
        let first = entry.firmware_side.map_or_else(
            || words(ps::Fixed::NoFirmwareSide),
            |side| {
                page_words(ps::Page::FirmwareSide {
                    side: text::plain(&Message::PortSide(side)),
                })
            },
        );
        {
            let open = imp.open.borrow();
            let Some(open) = open.as_ref() else {
                return;
            };
            open.showing.set(true);
            open.dialog.set_title(&port_text::port_title(&entry));
            let name = entry.correction.name.clone();
            if open.name.text() == *open.shown_name.borrow() {
                open.name.set_text(&name);
            }
            open.shown_name.replace(name);
            let mut choices = vec![first.as_str()];
            choices.extend(side_names.iter().map(String::as_str));
            open.side.set_model(Some(&gtk::StringList::new(&choices)));
            let at = entry
                .correction
                .side
                .and_then(|side| SIDES.iter().position(|s| *s == side))
                .map_or(0, |at| at + 1);
            open.side
                .set_selected(u32::try_from(at).unwrap_or_default());
            let drawn = entry.drawn_side();
            let across = drawn.is_some_and(Side::across);
            let (before, after, before_icon, after_icon) = if across {
                (
                    ps::Fixed::MoveLeft,
                    ps::Fixed::MoveRight,
                    "go-previous-symbolic",
                    "go-next-symbolic",
                )
            } else {
                (
                    ps::Fixed::MoveUp,
                    ps::Fixed::MoveDown,
                    "go-up-symbolic",
                    "go-down-symbolic",
                )
            };
            for (button, fixed, icon) in [
                (&open.earlier, before, before_icon),
                (&open.later, after, after_icon),
            ] {
                let words = words(fixed);
                button.set_icon_name(icon);
                button.set_tooltip_text(Some(&words));
                button.update_property(&[gtk::accessible::Property::Label(&words)]);
                button.set_sensitive(drawn.is_some());
            }
            open.hide.set_active(entry.correction.hidden);
            open.reset.set_sensitive(entry.corrected());
            open.showing.set(false);
        }
        self.show_template(&entry);
        self.show_devices(&entry);
        self.show_rules(&entry);
    }

    /// What the port's template in the active preset is, and the templates to write.
    fn show_template(&self, entry: &Entry) {
        let imp = self.imp();
        let open = imp.open.borrow();
        let Some(container) = open.as_ref().map(|open| open.template.clone()) else {
            return;
        };
        drop(open);
        clear(&container);
        let (active, applied) =
            imp.view.borrow().as_ref().map_or_default(|view| {
                (view.preset.clone(), view.template(&entry.port.id).cloned())
            });
        let Some(active_name) = active else {
            container.append(&wrapped(&words(ps::Fixed::NoActivePreset)));
            let go = gtk::Button::builder()
                .label(show_words(ps::Fixed::GoToPresets))
                .use_underline(true)
                .halign(gtk::Align::Start)
                .action_name("win.show-presets")
                .build();
            container.append(&go);
            return;
        };
        container.append(&wrapped(&applied.as_ref().map_or_else(
            || words(ps::Fixed::NoTemplate),
            |applied| text::plain(&Message::template_sentence(applied)),
        )));
        let idle = imp.waiting.get().is_none();
        if applied.as_ref().is_some_and(|applied| applied.stale) {
            let stale = wrapped(&words(ps::Fixed::TemplateStale));
            stale.add_css_class("warning");
            container.append(&stale);
            let regenerate = gtk::Button::builder()
                .label(show_words(ps::Fixed::Regenerate))
                .use_underline(true)
                .halign(gtk::Align::Start)
                .sensitive(idle)
                .build();
            regenerate.connect_clicked(glib::clone!(
                #[weak(rename_to = page)]
                self,
                move |_| page.write_template(Choice::Regenerate, false)
            ));
            container.append(&regenerate);
        }
        let buttons = gtk::FlowBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .column_spacing(6)
            .row_spacing(6)
            .homogeneous(false)
            .build();
        let button = |fixed: ps::Fixed| {
            let button = gtk::Button::builder()
                .label(show_words(fixed))
                .use_underline(true)
                .sensitive(idle)
                .build();
            buttons.append(&button);
            button
        };
        button(ps::Fixed::BlockEverything).connect_clicked(glib::clone!(
            #[weak(rename_to = page)]
            self,
            move |_| page.write_template(Choice::Block, false)
        ));
        button(ps::Fixed::OnlyDevices).connect_clicked(glib::clone!(
            #[weak(rename_to = page)]
            self,
            move |_| page.ask_devices()
        ));
        button(ps::Fixed::OnlyKind).connect_clicked(glib::clone!(
            #[weak(rename_to = page)]
            self,
            move |_| page.ask_kind()
        ));
        let remove = button(ps::Fixed::RemoveTemplate);
        remove.set_sensitive(idle && applied.is_some());
        remove.connect_clicked(glib::clone!(
            #[weak(rename_to = page)]
            self,
            move |_| page.write_template(Choice::Remove, false)
        ));
        container.append(&buttons);
        let first = wrapped(&page_words(ps::Page::WrittenFirst {
            preset: active_name,
        }));
        first.add_css_class("dimmed");
        container.append(&first);
    }

    /// What is plugged into the port, each with Allow, Block and Allow always.
    fn show_devices(&self, entry: &Entry) {
        let imp = self.imp();
        let Some(container) = imp.open.borrow().as_ref().map(|open| open.devices.clone()) else {
            return;
        };
        clear(&container);
        if entry.devices.is_empty() {
            container.append(&wrapped(&words(ps::Fixed::NothingPlugged)));
            return;
        }
        let list = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .css_classes(["boxed-list"])
            .build();
        for device in &entry.devices {
            list.append(&self.device_row(device));
        }
        container.append(&list);
    }

    fn device_row(&self, device: &Plugged) -> adw::ActionRow {
        let state = text::plain(&Message::plugged_state(device.state));
        let row = adw::ActionRow::builder()
            .title(port_text::device_name(&device.label))
            .subtitle(state.as_str())
            .use_markup(false)
            .build();
        let image = gtk::Image::from_icon_name(device_icon(device.state));
        image.set_accessible_role(gtk::AccessibleRole::Presentation);
        row.add_prefix(&image);
        row.upcast_ref::<gtk::Widget>()
            .update_property(&[gtk::accessible::Property::Label(&text::plain(
                &Message::port_device_accessible(&device.label, &state),
            ))]);
        // what can be asked for it, and whether anything can, is core's
        let (Some(handle), Some(offer)) = (device.handle, device.offer(self.imp().busy.get()))
        else {
            return row;
        };
        for (fixed, action, offered, enabled) in [
            (ps::Fixed::Allow, PortDeviceAction::Allow, true, offer.allow),
            (ps::Fixed::Block, PortDeviceAction::Block, true, offer.block),
            (
                ps::Fixed::AllowAlways,
                PortDeviceAction::AllowAlways,
                offer.always_offered,
                offer.allow_always,
            ),
        ] {
            if !offered {
                continue;
            }
            let button = gtk::Button::builder()
                .label(show_words(fixed))
                .use_underline(true)
                .valign(gtk::Align::Center)
                .sensitive(enabled)
                .build();
            button.connect_clicked(glib::clone!(
                #[weak(rename_to = page)]
                self,
                move |_| {
                    if let Some(open) = page.imp().open.take() {
                        open.dialog.force_close();
                    }
                    let handle = DeviceHandle(handle);
                    match action {
                        PortDeviceAction::Allow => act(handle, Action::Allow),
                        PortDeviceAction::Block => act(handle, Action::Block),
                        // the session has the window ask Allow always's question on the Devices page
                        PortDeviceAction::AllowAlways => session::with(|session| {
                            session.choose_device(handle, DeviceChoice::AllowAlways);
                        }),
                    }
                }
            ));
            row.add_suffix(&button);
        }
        row
    }

    /// The rules of the policy that name the port, as the session says them.
    fn show_rules(&self, entry: &Entry) {
        let imp = self.imp();
        let Some(container) = imp.open.borrow().as_ref().map(|open| open.rules.clone()) else {
            return;
        };
        clear(&container);
        let lines: Vec<String> = imp
            .view
            .borrow()
            .as_ref()
            .map_or_default(|view| view.rules(&entry.port.id).to_vec())
            .iter()
            .map(|row| {
                page_words(ps::Page::RuleLine {
                    target: text::plain(&Message::rule_target(row.target)),
                    rule: row.line_label().to_owned(),
                })
            })
            .collect();
        if lines.is_empty() {
            let none = wrapped(&words(ps::Fixed::NoRule));
            none.add_css_class("dimmed");
            container.append(&none);
        }
        for line in lines {
            container.append(&wrapped(&line));
        }
    }

    /// Asks the session to write what the user chose for the open port into the active preset.
    fn write_template(&self, choice: Choice, confirmed: bool) {
        let imp = self.imp();
        if imp.waiting.get().is_some() {
            return;
        }
        let Some(id) = imp.open.borrow().as_ref().map(|open| open.id.clone()) else {
            return;
        };
        let Some(entry) = self.entry(&id) else {
            return;
        };
        session::with(|session| {
            imp.asked.replace(Some(choice.clone()));
            let tag = session.write_port_template(&entry, choice, confirmed);
            imp.waiting.set(Some(tag));
        });
        self.refresh_dialog();
    }

    /// An edit of a preset ended: the page's template, when it is the one it waits for.
    pub fn edited(&self, tag: u64, answer: &Answer, names: &[String]) {
        let imp = self.imp();
        if imp.waiting.get() != Some(tag) {
            return;
        }
        imp.waiting.set(None);
        self.refresh_dialog();
        let Some(window) = self.root().and_downcast::<Window>() else {
            return;
        };
        match answer.problem {
            None => {
                let preset = imp
                    .view
                    .borrow()
                    .as_ref()
                    .and_then(|view| view.preset.clone())
                    .unwrap_or_default();
                let toast = adw::Toast::builder()
                    .title(glib::markup_escape_text(&page_words(
                        ps::Page::TemplateWritten { preset },
                    )))
                    .button_label(show_words(ps::Fixed::GoToPresets))
                    .action_name("win.show-presets")
                    .build();
                window.add_toast(toast);
            }
            Some(Problem::Lockout) => self.ask_lockout(names),
            Some(_) => window.tell(
                &page_words(ps::Page::TemplateNotWritten {
                    reason: answer.message.as_ref().map_or_default(text::plain),
                }),
                answer.tone,
            ),
        }
    }

    /// Asks before a template that would leave no keyboard or mouse.
    fn ask_lockout(&self, names: &[String]) {
        // the question is core's, the one of an edit that writes a port's template
        let question = Message::edit_lockout(editor::Action::PortTemplate, false, "", names);
        let dialog = adw::AlertDialog::new(
            Some(&text::plain(&question.title)),
            Some(&text::plain(&question.text)),
        );
        dialog.add_responses(&[
            ("cancel", &text::show_fixed(app::Fixed::Cancel)),
            ("write", &text::show(&question.confirm)),
        ]);
        dialog.set_response_appearance("write", adw::ResponseAppearance::Destructive);
        dialog.set_default_response(Some("cancel"));
        dialog.set_close_response("cancel");
        dialog.connect_response(
            Some("write"),
            glib::clone!(
                #[weak(rename_to = page)]
                self,
                move |_, _| {
                    let asked = page.imp().asked.borrow().clone();
                    if let Some(choice) = asked {
                        page.write_template(choice, true);
                    }
                }
            ),
        );
        self.present_over(&dialog);
    }

    /// Presents `dialog` over the port dialog when it is open, else over the window.
    fn present_over(&self, dialog: &adw::AlertDialog) {
        let parent = self
            .imp()
            .open
            .borrow()
            .as_ref()
            .map(|open| open.dialog.clone().upcast::<gtk::Widget>())
            .or_else(|| self.root().map(Cast::upcast::<gtk::Widget>));
        dialog.present(parent.as_ref());
    }

    /// Only devices I list: the connected devices to tick, those in this port ticked at first.
    fn ask_devices(&self) {
        let imp = self.imp();
        let Some(id) = imp.open.borrow().as_ref().map(|open| open.id.clone()) else {
            return;
        };
        let Some(entry) = self.entry(&id) else {
            return;
        };
        let devices = imp
            .view
            .borrow()
            .as_ref()
            .map_or_default(|view| view.devices.clone());
        let extra = gtk::Box::new(gtk::Orientation::Vertical, 6);
        extra.append(&wrapped(&words(ps::Fixed::OnlyDevicesExplained)));
        let mut checks = Vec::new();
        for device in &devices {
            let check = gtk::CheckButton::builder()
                .label(page_words(ps::Page::DeviceChoice {
                    device: port_text::device_name(device.label()),
                    port: device.port.clone(),
                }))
                .active(entry.holds(&device.port))
                .build();
            extra.append(&check);
            checks.push((device.handle.0, check));
        }
        let dialog = adw::AlertDialog::new(Some(&words(ps::Fixed::OnlyDevicesTitle)), None);
        dialog.set_extra_child(Some(&extra));
        dialog.add_responses(&[
            ("cancel", &text::show_fixed(app::Fixed::Cancel)),
            ("write", &show_words(ps::Fixed::WriteTemplate)),
        ]);
        dialog.set_response_appearance("write", adw::ResponseAppearance::Suggested);
        dialog.set_close_response("cancel");
        let any = checks.iter().any(|(_, check)| check.is_active());
        dialog.set_response_enabled("write", any);
        for (_, check) in &checks {
            check.connect_toggled(glib::clone!(
                #[weak]
                dialog,
                #[strong]
                checks,
                move |_| {
                    let any = checks.iter().any(|(_, check)| check.is_active());
                    dialog.set_response_enabled("write", any);
                }
            ));
        }
        dialog.connect_response(
            Some("write"),
            glib::clone!(
                #[weak(rename_to = page)]
                self,
                move |_, _| {
                    let handles = checks
                        .iter()
                        .filter(|(_, check)| check.is_active())
                        .map(|(handle, _)| DeviceHandle(*handle))
                        .collect();
                    page.write_template(Choice::Devices(handles), false);
                }
            ),
        );
        self.present_over(&dialog);
    }

    /// Only a kind of device: which kind, with what core warns of for it (the kind a stick that types belongs to).
    fn ask_kind(&self) {
        let names: Vec<String> = Kind::ALL
            .iter()
            .map(|kind| text::plain(&Message::PortKind(*kind)))
            .collect();
        let strings: Vec<&str> = names.iter().map(String::as_str).collect();
        let kinds = gtk::DropDown::from_strings(&strings);
        kinds.update_property(&[gtk::accessible::Property::Label(&words(
            ps::Fixed::KindOfDevice,
        ))]);
        // what core warns of for the kind chosen, if anything
        let warn = |warning: &gtk::Label, chosen: u32| {
            let said = Kind::ALL
                .get(usize::try_from(chosen).unwrap_or_default())
                .and_then(|kind| Message::kind_warning(*kind));
            warning.set_label(&said.as_ref().map_or_default(text::plain));
            warning.set_visible(said.is_some());
        };
        let warning = wrapped("");
        warning.add_css_class("warning");
        let extra = gtk::Box::new(gtk::Orientation::Vertical, 12);
        extra.append(&wrapped(&words(ps::Fixed::OnlyKindExplained)));
        extra.append(&kinds);
        extra.append(&warning);
        kinds.connect_selected_notify(glib::clone!(
            #[weak]
            warning,
            move |kinds| warn(&warning, kinds.selected())
        ));
        warn(&warning, kinds.selected());
        let dialog = adw::AlertDialog::new(Some(&words(ps::Fixed::OnlyKindTitle)), None);
        dialog.set_extra_child(Some(&extra));
        dialog.add_responses(&[
            ("cancel", &text::show_fixed(app::Fixed::Cancel)),
            ("write", &show_words(ps::Fixed::WriteTemplate)),
        ]);
        dialog.set_response_appearance("write", adw::ResponseAppearance::Suggested);
        dialog.set_close_response("cancel");
        dialog.connect_response(
            Some("write"),
            glib::clone!(
                #[weak(rename_to = page)]
                self,
                #[weak]
                kinds,
                move |_, _| {
                    if let Some(kind) =
                        Kind::ALL.get(usize::try_from(kinds.selected()).unwrap_or_default())
                    {
                        page.write_template(Choice::Kind(*kind), false);
                    }
                }
            ),
        );
        self.present_over(&dialog);
    }

    /// Asks the name for a new, duplicated or renamed layout.
    fn ask_layout(&self, mode: LayoutMode) {
        let (names, active, active_name) = self.layouts_now().unwrap_or_default();
        let (title, hint, save, form) = match (mode, active) {
            (LayoutMode::Rename, Some(index)) => (
                ps::Fixed::RenameLayoutTitle,
                words(ps::Fixed::RenameLayoutHint),
                ps::Fixed::Rename,
                LayoutForm::Rename(index),
            ),
            (LayoutMode::Rename, None) => return,
            (LayoutMode::Duplicate, _) => (
                ps::Fixed::DuplicateLayoutTitle,
                page_words(ps::Page::DuplicateLayoutHint {
                    layout: active_name,
                }),
                ps::Fixed::Create,
                LayoutForm::Duplicate,
            ),
            (LayoutMode::New, _) => (
                ps::Fixed::NewLayoutTitle,
                words(ps::Fixed::NewLayoutHint),
                ps::Fixed::Create,
                LayoutForm::New,
            ),
        };
        let field = gtk::Entry::builder()
            .placeholder_text(words(ps::Fixed::LayoutExample))
            .max_length(200)
            .activates_default(true)
            .build();
        field.update_property(&[gtk::accessible::Property::Label(&words(ps::Fixed::Name))]);
        if mode == LayoutMode::Rename {
            let current = self
                .imp()
                .view
                .borrow()
                .as_ref()
                .and_then(|view| view.layouts.current().map(|layout| layout.name.clone()))
                .unwrap_or_default();
            field.set_text(&current);
        }
        let _ = names;
        let extra = gtk::Box::new(gtk::Orientation::Vertical, 12);
        extra.append(&wrapped(&hint));
        extra.append(&field);
        let dialog = adw::AlertDialog::new(Some(&words(title)), None);
        dialog.set_extra_child(Some(&extra));
        dialog.add_responses(&[
            ("cancel", &text::show_fixed(app::Fixed::Cancel)),
            ("save", &show_words(save)),
        ]);
        dialog.set_response_appearance("save", adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some("save"));
        dialog.set_close_response("cancel");
        dialog.set_response_enabled("save", PortCorrection::layout_name_usable(&field.text()));
        field.connect_changed(glib::clone!(
            #[weak]
            dialog,
            move |field| {
                dialog.set_response_enabled(
                    "save",
                    PortCorrection::layout_name_usable(&field.text()),
                );
            }
        ));
        dialog.connect_response(
            Some("save"),
            glib::clone!(
                #[weak]
                field,
                move |_, _| {
                    if let Some(correction) = PortCorrection::from_layout_form(form, &field.text())
                    {
                        correct(correction);
                    }
                }
            ),
        );
        dialog.present(self.root().as_ref());
        field.grab_focus();
    }

    /// Asks before deleting the active layout.
    fn ask_delete_layout(&self) {
        let Some((_, Some(index), name)) = self.layouts_now() else {
            return;
        };
        let dialog = adw::AlertDialog::new(
            Some(&page_words(ps::Page::DeleteLayout { layout: name })),
            Some(&words(ps::Fixed::DeleteLayoutExplained)),
        );
        dialog.add_responses(&[
            ("cancel", &text::show_fixed(app::Fixed::Cancel)),
            ("delete", &show_words(ps::Fixed::Delete)),
        ]);
        dialog.set_response_appearance("delete", adw::ResponseAppearance::Destructive);
        dialog.set_default_response(Some("cancel"));
        dialog.set_close_response("cancel");
        dialog.connect_response(Some("delete"), move |_, _| {
            correct(PortCorrection::RemoveLayout(index));
        });
        dialog.present(self.root().as_ref());
    }
}

/// What the layout dialog does with the name it asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LayoutMode {
    New,
    Duplicate,
    Rename,
}

/// Asks the session to allow or block a device; a Block that would lock the user out comes back to the Devices page.
fn act(handle: DeviceHandle, action: Action) {
    session::with(|session| session.act(handle, action, false));
}

/// Hands a correction of the ports to the session, which saves it and reads the ports again.
fn correct(correction: PortCorrection) {
    session::with(|session| session.correct_ports(correction));
}

#[cfg(test)]
impl PortsPage {
    /// The page on screen, how many ports each side of the outline has (back, left, right, front), the rows of the
    /// other and the hub ports, and whether the outline shows.
    pub fn state(&self) -> (String, [usize; 4], usize, bool) {
        let imp = self.imp();
        let count = |container: &gtk::Box| {
            let mut n = 0;
            let mut child = container.first_child();
            while let Some(widget) = child {
                n += 1;
                child = widget.next_sibling();
            }
            n
        };
        let rows = |list: &gtk::ListBox| {
            let mut n = 0;
            while list.row_at_index(n).is_some() {
                n += 1;
            }
            usize::try_from(n).unwrap_or_default()
        };
        (
            imp.stack
                .visible_child_name()
                .map_or_else(String::new, |name| name.to_string()),
            [
                count(&imp.back),
                count(&imp.left),
                count(&imp.right),
                count(&imp.front),
            ],
            rows(&imp.others) + rows(&imp.dock),
            imp.outline.is_visible(),
        )
    }

    /// Opens the port dialog for `id`; answers whether it is open.
    pub fn open_for_test(&self, id: &str) -> bool {
        self.open_port(id);
        self.imp().open.borrow().is_some()
    }

    /// What the open port dialog says, as the text of its labels: of the port's template, and of the rules that
    /// name the port. `None` while no dialog is open.
    pub fn dialog_says(&self) -> Option<(Vec<String>, Vec<String>)> {
        let labels = |container: &gtk::Box| {
            let mut said = Vec::new();
            let mut child = container.first_child();
            while let Some(widget) = child {
                if let Some(label) = widget.downcast_ref::<gtk::Label>() {
                    said.push(label.label().to_string());
                }
                child = widget.next_sibling();
            }
            said
        };
        let open = self.imp().open.borrow();
        let open = open.as_ref()?;
        Some((labels(&open.template), labels(&open.rules)))
    }

    /// How many buttons the row of each device in the open port dialog has. `None` while no dialog is open.
    pub fn dialog_offers(&self) -> Option<Vec<usize>> {
        fn buttons(widget: &gtk::Widget) -> usize {
            let mut n = usize::from(widget.is::<gtk::Button>());
            let mut child = widget.first_child();
            while let Some(inner) = child {
                n += buttons(&inner);
                child = inner.next_sibling();
            }
            n
        }
        let open = self.imp().open.borrow();
        let list = open.as_ref()?.devices.first_child()?;
        let list = list.downcast_ref::<gtk::ListBox>()?;
        let mut offers = Vec::new();
        let mut index = 0;
        while let Some(row) = list.row_at_index(index) {
            offers.push(buttons(row.upcast_ref()));
            index += 1;
        }
        Some(offers)
    }

    /// Shows every port as a tree, or the outline again.
    pub fn toggle_tree(&self) {
        self.activate_action("ports.tree", None).ok();
    }
}
