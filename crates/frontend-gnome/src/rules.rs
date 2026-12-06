//! The Rules page (`ui/rules_page.blp`, `ui/rule_row.blp`): the rules of the policy, live from `USBGuard`, in the
//! order it decides in, each described in words with its text on demand, and Delete, with the warning before a delete
//! that may leave no keyboard or mouse. The session lists the rules (when the daemon is reached, when the window gains
//! focus, every few minutes, after every change the app makes, and when this page is shown) and works out the changes
//! between two listings; the page plays them. A rule's words about a device are plain text, which core has cleaned.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use adw::subclass::prelude::*;
use gtk::glib;
use usbguard_gui_core::devices::Change;
use usbguard_gui_core::rule::Target;
use usbguard_gui_core::rules_view::{Reach, Removal, RemoveOutcome, Row};
use usbguard_gui_core::text::Message;
use usbguard_gui_core::text::pages::app;
use usbguard_gui_core::text::pages::devices::{Fixed, Page as Devices};
use usbguard_gui_session::{RuleId, Rules, Session};

use crate::session;
use crate::text;
use crate::window::Window;

mod imp {
    use std::cell::{Cell, RefCell};

    use adw::subclass::prelude::*;
    use gtk::glib;
    use usbguard_gui_core::rules_view::Row;

    /// The warning open before a delete; `closed` once the page has closed it, so that its response does nothing.
    pub struct Open {
        pub id: u32,
        pub dialog: adw::AlertDialog,
        pub closed: std::rc::Rc<std::cell::Cell<bool>>,
    }

    #[derive(Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/marcosfarias/UsbguardGui/Gnome/rules_page.ui")]
    pub struct RulesPage {
        #[template_child]
        pub busy: TemplateChild<adw::Banner>,
        #[template_child]
        pub problem: TemplateChild<adw::Banner>,
        #[template_child]
        pub stack: TemplateChild<gtk::Stack>,
        #[template_child]
        pub list: TemplateChild<gtk::ListBox>,
        #[template_child]
        pub status: TemplateChild<adw::StatusPage>,
        /// The rows as the session sent them last, in the list's order.
        pub rows: RefCell<Vec<Row>>,
        pub connected: Cell<bool>,
        /// A listing has arrived since the daemon was reached.
        pub loaded: Cell<bool>,
        /// A delete, or a device request, waits for its password prompt.
        pub waiting: Cell<bool>,
        pub devices_waiting: Cell<bool>,
        pub lockout: RefCell<Option<Open>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for RulesPage {
        const NAME: &'static str = "UsbguardGuiRulesPage";
        type Type = super::RulesPage;
        type ParentType = adw::Bin;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for RulesPage {
        fn constructed(&self) {
            self.parent_constructed();
            self.obj().set_up();
        }
    }

    impl WidgetImpl for RulesPage {}
    impl BinImpl for RulesPage {}

    #[derive(Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/marcosfarias/UsbguardGui/Gnome/rule_row.ui")]
    pub struct RuleRow {
        #[template_child]
        pub icon: TemplateChild<gtk::Image>,
        #[template_child]
        pub title: TemplateChild<gtk::Label>,
        #[template_child]
        pub decision: TemplateChild<gtk::Label>,
        #[template_child]
        pub maker: TemplateChild<gtk::Label>,
        #[template_child]
        pub details: TemplateChild<gtk::Label>,
        #[template_child]
        pub rule_text: TemplateChild<gtk::Label>,
        #[template_child]
        pub show_text: TemplateChild<gtk::ToggleButton>,
        #[template_child]
        pub delete: TemplateChild<gtk::Button>,
        pub id: Cell<u32>,
        /// The rule's name, as a sentence names it; empty when it names no device.
        pub label: RefCell<String>,
        pub readable: Cell<bool>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for RuleRow {
        const NAME: &'static str = "UsbguardGuiRuleRow";
        type Type = super::RuleRow;
        type ParentType = gtk::ListBoxRow;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for RuleRow {}
    impl WidgetImpl for RuleRow {}
    impl ListBoxRowImpl for RuleRow {}
}

glib::wrapper! {
    pub struct RulesPage(ObjectSubclass<imp::RulesPage>)
        @extends adw::Bin, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

glib::wrapper! {
    pub struct RuleRow(ObjectSubclass<imp::RuleRow>)
        @extends gtk::ListBoxRow, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::Actionable;
}

/// The icon of what a rule does, which its words go with: it is never told by the icon alone.
const fn target_icon(target: Option<Target>) -> &'static str {
    match target {
        Some(Target::Allow) => "object-select-symbolic",
        Some(Target::Block) => "system-lock-screen-symbolic",
        Some(Target::Reject) => "dialog-error-symbolic",
        Some(Target::Match | Target::Device) => "edit-find-symbolic",
        None => "dialog-warning-symbolic",
    }
}

/// How the question before a delete names the rule.
fn rule_name(label: &str) -> String {
    if label.is_empty() {
        text::devices(Fixed::ThisRule)
    } else {
        label.to_owned()
    }
}

impl RuleRow {
    fn new() -> Self {
        let this: Self = glib::Object::new();
        let imp = this.imp();
        imp.delete.set_label(&text::show_devices(Fixed::Delete));
        imp.show_text
            .set_label(&text::show_devices(Fixed::ShowRuleText));
        imp.rule_text
            .update_property(&[gtk::accessible::Property::Label(&text::devices(
                Fixed::RuleText,
            ))]);
        imp.show_text.connect_toggled(glib::clone!(
            #[weak(rename_to = row)]
            this,
            move |toggle| {
                let shown = toggle.is_active();
                toggle.set_label(&text::show_devices(if shown {
                    Fixed::HideRuleText
                } else {
                    Fixed::ShowRuleText
                }));
                row.imp()
                    .rule_text
                    .set_visible(shown || !row.imp().readable.get());
            }
        ));
        imp.delete.connect_clicked(glib::clone!(
            #[weak(rename_to = row)]
            this,
            move |_| delete(row.imp().id.get(), false)
        ));
        this
    }

    /// Shows `row`, the rule at `position` in the policy (from 1).
    fn show(&self, row: &Row, position: usize) {
        let imp = self.imp();
        imp.id.set(row.id.0);
        imp.label.replace(row.label().to_owned());
        imp.readable.set(row.readable());
        imp.icon.set_icon_name(Some(target_icon(row.target)));
        let title = if !row.readable() {
            text::devices(Fixed::RuleNotUnderstood)
        } else if row.reach == Reach::EveryDevice {
            text::devices(Fixed::EveryDevice)
        } else if row.label().is_empty() {
            text::devices(Fixed::MatchingDevices)
        } else {
            row.label().to_owned()
        };
        imp.title.set_label(&title);
        let decision = if row.readable() {
            text::devices_page(Devices::RuleDecision {
                target: text::plain(&Message::rule_target(row.target)),
                reach: Message::reach_text(row.reach),
            })
        } else {
            row.problem.clone()
        };
        imp.decision.set_label(&decision);
        let maker = [row.vendor.as_str(), row.product.as_str()]
            .iter()
            .filter(|part| !part.is_empty())
            .copied()
            .collect::<Vec<_>>()
            .join(" ");
        let second = if maker.is_empty() {
            row.device_id.clone()
        } else {
            text::devices_page(Devices::MakerAndId {
                maker: maker.clone(),
                id: row.device_id.clone(),
            })
        };
        imp.maker.set_label(&second);
        imp.maker.set_visible(!second.is_empty());
        let mut details = Vec::new();
        if !row.port.is_empty() {
            details.push(text::devices_page(Devices::Port {
                port: row.port.clone(),
            }));
        }
        if !row.kinds.is_empty() {
            details.push(text::list(
                &row.kinds
                    .iter()
                    .copied()
                    .map(Message::DeviceKind)
                    .collect::<Vec<_>>(),
            ));
        }
        if row.conditional {
            details.push(text::devices(Fixed::UnderCondition));
        }
        if !row.comment.is_empty() {
            details.push(row.comment.clone());
        }
        let details = details.join(" · ");
        imp.details.set_label(&details);
        imp.details.set_visible(!details.is_empty());
        imp.rule_text.set_label(&row.text);
        // a rule that cannot be read shows its text: there is nothing else to show of it
        imp.show_text.set_visible(row.readable());
        imp.rule_text
            .set_visible(imp.show_text.is_active() || !row.readable());
        self.update_property(&[
            gtk::accessible::Property::Label(&text::devices_page(Devices::RuleAccessible {
                position: u64::try_from(position).unwrap_or(u64::MAX),
                rule: title,
                decision,
            })),
            gtk::accessible::Property::Description(&maker),
        ]);
    }

    /// Whether Delete takes a click: not while a request waits for its password prompt.
    fn set_waiting(&self, waiting: bool) {
        self.imp().delete.set_sensitive(!waiting);
    }
}

impl RulesPage {
    fn set_up(&self) {
        let imp = self.imp();
        imp.busy.set_title(&text::devices(Fixed::WaitingForPrompt));
        imp.problem
            .set_button_label(Some(&text::app(app::Fixed::Retry)));
        imp.problem
            .connect_button_clicked(|_| session::with(Session::refresh_rules));
        self.show_status();
    }

    /// The daemon is reached, or no longer is: without it, an open question has nothing to act on.
    pub fn set_connected(&self, connected: bool) {
        let imp = self.imp();
        imp.connected.set(connected);
        if !connected {
            close(&imp.lockout);
        }
        self.show_status();
    }

    /// The rules, as the session listed them.
    pub fn show_rules(&self, rules: &Rules) {
        let imp = self.imp();
        match rules {
            Rules::Listed { rows, changes, .. } => {
                imp.loaded.set(true);
                imp.problem.set_revealed(false);
                self.play(rows, changes.as_deref());
            }
            Rules::Failed(error) => {
                imp.problem
                    .set_title(&text::plain(&Message::rules_not_listed_because(error)));
                imp.problem.set_revealed(true);
            }
            Rules::Cleared => {
                imp.loaded.set(false);
                imp.problem.set_revealed(false);
                self.play(&[], None);
            }
        }
        self.show_status();
    }

    /// Plays `changes`, which turn the rows now into `rows`, so that the list keeps its place; with none, the rows are
    /// made again as a whole.
    fn play(&self, rows: &[Row], changes: Option<&[Change]>) {
        let imp = self.imp();
        if let Some(changes) = changes {
            for change in changes {
                self.play_one(*change);
            }
        } else {
            imp.list.remove_all();
            for _ in rows {
                let widget = RuleRow::new();
                widget.set_waiting(self.waiting());
                imp.list.append(&widget);
            }
        }
        // why: an insert or a removal moves every rule after it, and each row's name says its place in the policy
        for (at, row) in rows.iter().enumerate() {
            if let Some(widget) = imp.list.row_at_index(index(at)).and_downcast::<RuleRow>() {
                widget.show(row, at + 1);
            }
        }
        imp.rows.replace(rows.to_vec());
        // a warning for a rule that is not in the list any more has nothing to act on
        let gone = imp
            .lockout
            .borrow()
            .as_ref()
            .is_some_and(|open| !rows.iter().any(|row| row.id.0 == open.id));
        if gone {
            close(&imp.lockout);
        }
    }

    /// Plays one change of the rows into the list; an update is shown with the rest.
    fn play_one(&self, change: Change) {
        let list = &self.imp().list;
        match change {
            Change::Remove(at) => {
                if let Some(widget) = list.row_at_index(index(at)) {
                    list.remove(&widget);
                }
            }
            Change::Insert(at) => {
                let widget = RuleRow::new();
                widget.set_waiting(self.waiting());
                list.insert(&widget, index(at));
            }
            Change::Update(_) => {}
        }
    }

    /// The list, or the page that says why there is none.
    fn show_status(&self) {
        let imp = self.imp();
        let empty = imp.rows.borrow().is_empty();
        let status = if !imp.connected.get() {
            Some((text::devices(Fixed::RulesNotConnected), None))
        } else if !imp.loaded.get() && !imp.problem.is_revealed() {
            Some((text::devices(Fixed::LoadingRules), None))
        } else if imp.loaded.get() && empty {
            Some((
                text::devices(Fixed::NoRules),
                Some(text::devices(Fixed::NoRulesExplained)),
            ))
        } else {
            None
        };
        if let Some((title, description)) = status {
            imp.status.set_title(&title);
            imp.status.set_description(
                description
                    .map(|description| glib::markup_escape_text(&description))
                    .as_deref(),
            );
            imp.stack.set_visible_child_name("status");
        } else {
            imp.stack.set_visible_child_name("list");
        }
    }

    fn waiting(&self) -> bool {
        let imp = self.imp();
        imp.waiting.get() || imp.devices_waiting.get()
    }

    /// A delete waits for its password prompt, or no longer does.
    /// The rows as the session sent them last.
    pub fn rows(&self) -> Vec<Row> {
        self.imp().rows.borrow().clone()
    }

    pub fn set_busy(&self, busy: bool) {
        let imp = self.imp();
        imp.waiting.set(busy);
        imp.busy.set_revealed(busy);
        self.update_waiting();
    }

    /// A device request waits for its password prompt, or no longer does: one prompt at a time.
    pub fn set_devices_busy(&self, busy: bool) {
        self.imp().devices_waiting.set(busy);
        self.update_waiting();
    }

    fn update_waiting(&self) {
        let waiting = self.waiting();
        let mut child = self.imp().list.first_child();
        while let Some(widget) = child {
            if let Some(row) = widget.downcast_ref::<RuleRow>() {
                row.set_waiting(waiting);
            }
            child = widget.next_sibling();
        }
    }

    /// What came of a delete; `label` names the rule as the listing it was deleted from showed it.
    pub fn removed(&self, removal: &Removal, outcome: &RemoveOutcome, label: &str) {
        match outcome {
            RemoveOutcome::Done | RemoveOutcome::Busy => {}
            RemoveOutcome::NeedsConfirmation { lockout, names } => {
                self.ask_lockout(removal.id.0, &rule_name(label), lockout.certainty, names);
            }
            _ => self.say_removed(outcome, label),
        }
    }

    /// Says why a delete did nothing: that the rule changed meanwhile, or what failed.
    fn say_removed(&self, outcome: &RemoveOutcome, label: &str) {
        let rule = if label.is_empty() {
            text::plain(&Message::RuleWithoutName)
        } else {
            label.to_owned()
        };
        let (Some(message), Some(window)) = (
            Message::removal_outcome(&rule, outcome),
            self.root().and_downcast::<Window>(),
        ) else {
            return;
        };
        let words = text::plain(&message);
        if matches!(outcome, RemoveOutcome::Changed) {
            window.toast(&words);
        } else {
            window.alert(&words);
        }
    }

    /// Asks before deleting a rule without which no keyboard or mouse may work.
    fn ask_lockout(
        &self,
        id: u32,
        rule: &str,
        certainty: usbguard_gui_core::guard::Certainty,
        names: &[String],
    ) {
        let imp = self.imp();
        close(&imp.lockout);
        let dialog = adw::AlertDialog::new(
            Some(&text::plain(&Message::LockoutDeleteTitle(certainty))),
            Some(&text::plain(&Message::LockoutDelete {
                certainty,
                device: rule.to_owned(),
                names: names.to_vec(),
            })),
        );
        dialog.add_responses(&[
            ("cancel", &text::show_fixed(app::Fixed::Cancel)),
            ("delete", &text::show_devices(Fixed::DeleteAnyway)),
        ]);
        dialog.set_response_appearance("delete", adw::ResponseAppearance::Destructive);
        dialog.set_default_response(Some("cancel"));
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
                    page.imp().lockout.take();
                    if response == "delete" {
                        delete(id, true);
                    }
                }
            ),
        );
        dialog.present(self.root().as_ref());
        imp.lockout.replace(Some(imp::Open { id, dialog, closed }));
    }
}

/// Asks the session to delete the rule `id`; `confirmed`: the user has seen the lock-out warning.
fn delete(id: u32, confirmed: bool) {
    session::with(|session| session.remove_rule(RuleId(id), confirmed));
}

/// Closes the warning in `slot`, if one is open, so that it does nothing.
fn close(slot: &RefCell<Option<imp::Open>>) {
    if let Some(open) = slot.take() {
        open.closed.set(true);
        open.dialog.force_close();
    }
}

fn index(at: usize) -> i32 {
    i32::try_from(at).unwrap_or(i32::MAX)
}

#[cfg(test)]
impl RulesPage {
    /// The titles of the rows on the list, in order.
    pub fn titles(&self) -> Vec<String> {
        let mut titles = Vec::new();
        let mut child = self.imp().list.first_child();
        while let Some(widget) = child {
            if let Some(row) = widget.downcast_ref::<RuleRow>() {
                titles.push(row.imp().title.label().to_string());
            }
            child = widget.next_sibling();
        }
        titles
    }

    /// The page on screen (`list` or `status`), whether the busy and problem banners show, and whether the warning
    /// before a delete is open.
    pub fn open_state(&self) -> (String, bool, bool, bool) {
        let imp = self.imp();
        (
            imp.stack
                .visible_child_name()
                .map_or_else(String::new, |name| name.to_string()),
            imp.busy.is_revealed(),
            imp.problem.is_revealed(),
            imp.lockout.borrow().is_some(),
        )
    }
}
