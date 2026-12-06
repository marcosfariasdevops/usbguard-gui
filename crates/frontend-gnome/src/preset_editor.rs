//! The editor of one preset, at parity with the KDE pages of a preset's rules and its text: the rules in the order
//! `USBGuard` decides in, each with the Enabled switch, Change to, Move up and down and Delete, and Add rule from a
//! connected device or typed; and the whole preset as rule text, with the line, column and word of an error. Each is
//! a dialog over the Presets page. The edits are the session's (`EditRequest`), which reads the connected devices for
//! the lock-out guard first; how a typed rule or text is judged is core's (`rule_problem`, `text_problem`). The
//! editor keeps the tag of the edit it waits for, so the Ports page and the editor do not take each other's answers.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use adw::prelude::*;
use gtk::{gio, glib};
use usbguard_gui_core::active::Status;
use usbguard_gui_core::editor::{Action, Edit, rule_problem, text_problem};
use usbguard_gui_core::rule::Target;
use usbguard_gui_core::rules_view::{Reach, Row};
use usbguard_gui_core::text::Message;
use usbguard_gui_core::text::pages::presets::{Fixed, Page as Presets, RuleFacts};
use usbguard_gui_session::{Answer, DeviceHandle, EditChange, EditRequest, Problem};

use crate::preset_review::{
    alert, count, escaped, more_button, page_words, show_words, words, wrapped,
};
use crate::presets::PresetsPage;
use crate::session;
use crate::text;
use crate::window::Window;

/// An edit the editor sends, kept to send again once the user confirmed a lock-out.
#[derive(Clone, Debug)]
enum Change {
    Target(usize, &'static str),
    Enabled(usize, bool),
    Delete(usize),
    Move(usize, bool),
    AddRule(String),
    AddDevice(u32, bool),
    Text(String),
}

impl Change {
    /// The edit as the session takes it.
    fn edit(&self) -> EditChange {
        match self {
            Self::Target(at, target) => EditChange::Rule(Edit::target_by_keyword(*at, target)),
            Self::Enabled(at, enabled) => EditChange::Rule(Edit::SetEnabled {
                at: *at,
                enabled: *enabled,
            }),
            Self::Delete(at) => EditChange::Rule(Edit::Delete { at: *at }),
            Self::Move(at, up) => EditChange::Rule(Edit::moved(*at, *up)),
            Self::AddRule(rule) => EditChange::Add(rule.clone()),
            Self::AddDevice(handle, only_port) => EditChange::Device {
                handle: DeviceHandle(*handle),
                only_port: *only_port,
            },
            Self::Text(text) => EditChange::Text(text.clone()),
        }
    }

    /// What the edit is, which the lock-out's title is chosen by.
    const fn action(&self) -> Action {
        match self {
            Self::Target(..) => Action::Target,
            Self::Enabled(..) => Action::Enabled,
            Self::Delete(_) => Action::Delete,
            Self::Move(_, true) => Action::MoveUp,
            Self::Move(_, false) => Action::MoveDown,
            Self::AddRule(_) | Self::AddDevice(..) => Action::Add,
            Self::Text(_) => Action::Text,
        }
    }

    /// The word of the button that sends it again after the lock-out warning.
    const fn anyway(&self) -> Fixed {
        match self {
            Self::Delete(_) => Fixed::DeleteAnyway,
            Self::Enabled(_, true) => Fixed::EnableAnyway,
            Self::Enabled(_, false) => Fixed::DisableAnyway,
            Self::Move(..) => Fixed::MoveAnyway,
            Self::Text(_) => Fixed::SaveAnyway,
            _ => Fixed::ChangeAnyway,
        }
    }
}

/// The last edit sent: what it was, the rule as it was stored, and how a sentence names the rule.
#[derive(Clone, Debug)]
struct Sent {
    change: Change,
    expected: String,
    label: String,
}

/// The dialog of a preset's rules.
struct RulesDialog {
    dialog: adw::Dialog,
    gone: adw::Banner,
    busy: adw::Banner,
    changed: adw::Banner,
    unreadable: adw::Banner,
    order: gtk::Label,
    list: gtk::ListBox,
    empty: adw::StatusPage,
    add: gtk::Button,
    menu: gtk::MenuButton,
    actions: gio::SimpleActionGroup,
}

/// The dialog of a preset's rule text.
struct TextDialog {
    dialog: adw::Dialog,
    gone: adw::Banner,
    changed: adw::Banner,
    problem: adw::Banner,
    explained: gtk::Label,
    view: gtk::TextView,
    save: gtk::Button,
    menu: gtk::MenuButton,
    actions: gio::SimpleActionGroup,
    /// The text as saved when the dialog loaded it or saved it last: what a save expects to replace.
    original: RefCell<String>,
    /// Where the parser stopped, from 1; 0 for no place.
    at: Cell<(usize, usize)>,
    /// The text is valid.
    valid: Cell<bool>,
}

/// The editor of the preset `id`, while one of its dialogs is open.
pub struct Editor {
    me: Weak<Self>,
    page: glib::WeakRef<PresetsPage>,
    id: String,
    rules: RefCell<Option<RulesDialog>>,
    text: RefCell<Option<TextDialog>>,
    /// The tag of the edit this editor waits for.
    waiting: Cell<Option<u64>>,
    sent: RefCell<Option<Sent>>,
}

/// The icon of what a rule does, which its words go with: it is never told by the icon alone.
const fn target_icon(target: Option<Target>) -> &'static str {
    match target {
        Some(Target::Allow) => "object-select-symbolic",
        Some(Target::Block) => "system-lock-screen-symbolic",
        Some(Target::Reject) => "dialog-error-symbolic",
        _ => "edit-find-symbolic",
    }
}

/// How a sentence names a rule.
fn name_of(label: &str) -> String {
    if label.is_empty() {
        words(Fixed::ThisRule)
    } else {
        label.to_owned()
    }
}

fn banner() -> adw::Banner {
    adw::Banner::builder().use_markup(false).build()
}

fn icon_button(icon: &str, fixed: Fixed, hint: Fixed) -> gtk::Button {
    let button = gtk::Button::builder()
        .icon_name(icon)
        .valign(gtk::Align::Center)
        .tooltip_text(words(hint))
        .build();
    button.add_css_class("flat");
    button.update_property(&[gtk::accessible::Property::Label(&words(fixed))]);
    button
}

/// A dialog with a header bar, the banners at its top and `content`.
fn editor_dialog(
    banners: &[&adw::Banner],
    end: &[&gtk::Widget],
    content: &impl IsA<gtk::Widget>,
) -> adw::Dialog {
    let header = adw::HeaderBar::new();
    for widget in end.iter().rev() {
        header.pack_end(*widget);
    }
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&header);
    for banner in banners {
        toolbar.add_top_bar(*banner);
    }
    toolbar.set_content(Some(content));
    adw::Dialog::builder()
        .content_width(720)
        .content_height(640)
        .child(&toolbar)
        .build()
}

impl Editor {
    /// The editor of the preset `id`, named `name`, on `page`; no dialog is open yet.
    pub fn new(page: &PresetsPage, id: &str) -> Rc<Self> {
        Rc::new_cyclic(|me| Self {
            me: me.clone(),
            page: page.downgrade(),
            id: id.to_owned(),
            rules: RefCell::new(None),
            text: RefCell::new(None),
            waiting: Cell::new(None),
            sent: RefCell::new(None),
        })
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    /// Closes both dialogs.
    pub fn close(&self) {
        let rules = self
            .rules
            .borrow()
            .as_ref()
            .map(|rules| rules.dialog.clone());
        let text = self.text.borrow().as_ref().map(|text| text.dialog.clone());
        for dialog in [text, rules].into_iter().flatten() {
            dialog.force_close();
        }
    }

    fn page(&self) -> Option<PresetsPage> {
        self.page.upgrade()
    }

    /// The preset's name now, empty when it is gone.
    fn name(&self) -> String {
        self.page()
            .and_then(|page| page.view())
            .and_then(|view| {
                view.presets
                    .get(&self.id)
                    .map(|preset| preset.name().to_owned())
            })
            .unwrap_or_default()
    }

    /// Whether this preset is the active one and the rules `USBGuard` has no longer match it.
    fn active_modified(&self) -> bool {
        self.page()
            .and_then(|page| page.active())
            .is_some_and(|active| {
                active.id.as_deref() == Some(self.id.as_str()) && active.status == Status::Modified
            })
    }

    fn is_active(&self) -> bool {
        self.page()
            .and_then(|page| page.active())
            .is_some_and(|active| active.id.as_deref() == Some(self.id.as_str()))
    }

    /// Whether Apply can be asked for from the editor: the window lets a preset be applied and every line is
    /// understood.
    fn can_apply(&self, unreadable: usize) -> bool {
        self.page().is_some_and(|page| page.facts().open()) && unreadable == 0
    }

    /// Leaves the editor and asks to apply the preset.
    fn apply(&self) {
        let name = self.name();
        self.close();
        if let Some(page) = self.page() {
            page.ask_apply(&self.id, &name);
        }
    }

    /// Shows the dialogs as the preset and the active preset are now.
    pub fn refresh(&self) {
        self.refresh_rules();
        self.refresh_text();
    }

    /// Opens the dialog of the rules, or raises it.
    pub fn show_rules(&self) {
        if self.rules.borrow().is_none() {
            let rules = self.build_rules();
            self.rules.replace(Some(rules));
        }
        self.refresh_rules();
        let dialog = self
            .rules
            .borrow()
            .as_ref()
            .map(|rules| rules.dialog.clone());
        if let (Some(dialog), Some(page)) = (dialog, self.page()) {
            dialog.present(page.root().as_ref());
        }
    }

    /// Opens the dialog of the text, over the rules when they are open.
    pub fn show_text(&self) {
        if self.text.borrow().is_none() {
            let text = self.build_text();
            self.text.replace(Some(text));
            self.load_text();
        }
        self.refresh_text();
        let dialog = self.text.borrow().as_ref().map(|text| text.dialog.clone());
        let parent = self.over();
        if let Some(dialog) = dialog {
            dialog.present(parent.as_ref());
        }
    }

    /// What a dialog of the editor is presented over: the rules when they are open, else the window.
    fn over(&self) -> Option<gtk::Widget> {
        self.rules
            .borrow()
            .as_ref()
            .map(|rules| rules.dialog.clone().upcast::<gtk::Widget>())
            .or_else(|| self.page().and_then(|page| page.root()).map(Cast::upcast))
    }

    /// What an alert of the text is presented over: the text when it is open.
    fn over_text(&self) -> Option<gtk::Widget> {
        self.text
            .borrow()
            .as_ref()
            .map(|text| text.dialog.clone().upcast::<gtk::Widget>())
            .or_else(|| self.over())
    }

    /// A dialog closed: the page lets the editor go once both are.
    fn closed(&self) {
        if self.rules.borrow().is_none()
            && self.text.borrow().is_none()
            && let Some(page) = self.page()
        {
            page.editor_closed(&self.id);
        }
    }

    fn build_rules(&self) -> RulesDialog {
        let add = gtk::Button::builder()
            .icon_name("list-add-symbolic")
            .tooltip_text(words(Fixed::AddRule))
            .build();
        add.update_property(&[gtk::accessible::Property::Label(&words(Fixed::AddRule))]);
        let menu = more_button(&gio::Menu::new());
        let (gone, busy, changed, unreadable) = (banner(), banner(), banner(), banner());
        gone.set_title(&words(Fixed::PresetGone));
        busy.set_title(&words(Fixed::CheckingDevices));
        unreadable.set_button_label(Some(&show_words(Fixed::EditAsText)));
        let order = wrapped(&words(Fixed::OrderExplained));
        order.add_css_class("dimmed");
        let list = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .valign(gtk::Align::Start)
            .css_classes(["boxed-list"])
            .build();
        let empty_add = gtk::Button::builder()
            .label(show_words(Fixed::AddRule))
            .use_underline(true)
            .halign(gtk::Align::Center)
            .css_classes(["pill", "suggested-action"])
            .build();
        let empty = adw::StatusPage::builder()
            .icon_name("view-list-symbolic")
            .title(escaped(&words(Fixed::NoRules)))
            .description(escaped(&words(Fixed::NoRulesExplained)))
            .child(&empty_add)
            .css_classes(["compact"])
            .build();
        let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
        content.append(&order);
        content.append(&list);
        content.append(&empty);
        let clamp = adw::Clamp::builder()
            .maximum_size(800)
            .margin_top(12)
            .margin_bottom(12)
            .margin_start(12)
            .margin_end(12)
            .child(&content)
            .build();
        let scrolled = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .child(&clamp)
            .build();
        let dialog = editor_dialog(
            &[&gone, &busy, &changed, &unreadable],
            &[add.upcast_ref(), menu.upcast_ref()],
            &scrolled,
        );
        let rules = RulesDialog {
            dialog,
            gone,
            busy,
            changed,
            unreadable,
            order,
            list,
            empty,
            add,
            menu,
            actions: gio::SimpleActionGroup::new(),
        };
        self.wire_rules(&rules, &empty_add);
        rules
    }

    fn wire_rules(&self, rules: &RulesDialog, empty_add: &gtk::Button) {
        let me = self.me.clone();
        for button in [&rules.add, empty_add] {
            let me = me.clone();
            button.connect_clicked(move |_| {
                if let Some(editor) = me.upgrade() {
                    editor.ask_add();
                }
            });
        }
        let to_text = me.clone();
        rules.unreadable.connect_button_clicked(move |_| {
            if let Some(editor) = to_text.upgrade() {
                editor.show_text();
            }
        });
        let actions = &rules.actions;
        let text = gio::SimpleAction::new("text", None);
        let to_text = me.clone();
        text.connect_activate(move |_, _| {
            if let Some(editor) = to_text.upgrade() {
                editor.show_text();
            }
        });
        let apply = gio::SimpleAction::new("apply", None);
        let to_apply = me.clone();
        apply.connect_activate(move |_, _| {
            if let Some(editor) = to_apply.upgrade() {
                editor.apply();
            }
        });
        actions.add_action(&text);
        actions.add_action(&apply);
        rules.dialog.insert_action_group("editor", Some(actions));
        rules.dialog.connect_closed(move |_| {
            if let Some(editor) = me.upgrade() {
                editor.rules.replace(None);
                editor.closed();
            }
        });
    }

    fn refresh_rules(&self) {
        let rules = self.rules.borrow();
        let Some(dialog) = rules.as_ref() else {
            return;
        };
        let found = self
            .page()
            .and_then(|page| page.view())
            .and_then(|view| view.rules(&self.id));
        let name = found.as_ref().map_or_default(|found| found.name.clone());
        dialog.dialog.set_title(&if found.is_some() {
            page_words(Presets::RulesOf {
                preset: name.clone(),
            })
        } else {
            words(Fixed::RulesTitle)
        });
        dialog.gone.set_revealed(found.is_none());
        dialog.busy.set_revealed(self.waiting.get().is_some());
        let modified = found.is_some() && self.active_modified();
        dialog
            .changed
            .set_title(&page_words(Presets::ChangedActive { preset: name }));
        dialog.changed.set_revealed(modified);
        let unreadable = found.as_ref().map_or(0, |found| found.unreadable);
        dialog
            .unreadable
            .set_title(&page_words(Presets::Unreadable {
                count: count(unreadable),
            }));
        dialog.unreadable.set_revealed(unreadable > 0);
        let can_edit = found.is_some() && self.waiting.get().is_none();
        dialog.add.set_sensitive(can_edit);
        let menu = gio::Menu::new();
        menu.append(Some(&show_words(Fixed::EditAsText)), Some("editor.text"));
        if modified {
            menu.append(Some(&show_words(Fixed::ApplyAsks)), Some("editor.apply"));
        }
        dialog.menu.set_menu_model(Some(&menu));
        set_enabled(&dialog.actions, "apply", self.can_apply(unreadable));
        set_enabled(&dialog.actions, "text", found.is_some());
        dialog.order.set_visible(found.is_some());
        dialog.list.remove_all();
        let rows = found.map_or_default(|found| found.rows);
        for (at, (row, disabled)) in rows.iter().enumerate() {
            dialog
                .list
                .append(&self.rule_row(row, *disabled, at, rows.len(), can_edit));
        }
        dialog.list.set_visible(!rows.is_empty());
        dialog
            .empty
            .set_visible(rows.is_empty() && !dialog.gone.is_revealed());
    }

    /// A rule's row: what it does in words, its text when expanded, the Enabled switch, Move up and down, and the
    /// other edits in a menu.
    fn rule_row(
        &self,
        row: &Row,
        disabled: bool,
        at: usize,
        rules: usize,
        can_edit: bool,
    ) -> adw::ExpanderRow {
        let title = if row.reach == Reach::EveryDevice {
            words(Fixed::EveryDevice)
        } else if row.label().is_empty() {
            words(Fixed::MatchingDevices)
        } else {
            row.label().to_owned()
        };
        let decision = page_words(Presets::Decision {
            target: text::plain(&Message::rule_target(row.target)),
            reach: Message::reach_text(row.reach),
        });
        let maker = [row.vendor.as_str(), row.product.as_str()]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        let second = if maker.is_empty() {
            row.device_id.clone()
        } else {
            page_words(Presets::Maker {
                maker: maker.clone(),
                id: row.device_id.clone(),
            })
        };
        let details = page_words(Presets::Details(RuleFacts {
            disabled,
            port: row.port.clone(),
            kinds: text::list(
                &row.kinds
                    .iter()
                    .copied()
                    .map(Message::DeviceKind)
                    .collect::<Vec<_>>(),
            ),
            conditional: row.conditional,
            comment: row.comment.clone(),
        }));
        let subtitle = [decision.as_str(), second.as_str(), details.as_str()]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        let widget = adw::ExpanderRow::builder()
            .title(title.as_str())
            .subtitle(subtitle.as_str())
            .use_markup(false)
            .subtitle_lines(0)
            .build();
        let position = gtk::Label::new(Some(&page_words(Presets::Position {
            position: count(at + 1),
        })));
        position.add_css_class("dimmed");
        position.set_accessible_role(gtk::AccessibleRole::Presentation);
        widget.add_prefix(&position);
        let icon = gtk::Image::from_icon_name(target_icon(row.target));
        icon.set_accessible_role(gtk::AccessibleRole::Presentation);
        widget.add_prefix(&icon);
        let rule_text = wrapped(&row.text);
        rule_text.set_selectable(true);
        rule_text.set_wrap_mode(gtk::pango::WrapMode::Char);
        rule_text.add_css_class("monospace");
        rule_text.set_margin_top(6);
        rule_text.set_margin_bottom(6);
        rule_text.set_margin_start(12);
        rule_text.set_margin_end(12);
        rule_text.update_property(&[gtk::accessible::Property::Label(&words(
            Fixed::RuleTextAccessible,
        ))]);
        widget.add_row(&rule_text);
        widget.upcast_ref::<gtk::Widget>().update_property(&[
            gtk::accessible::Property::Label(&page_words(Presets::RuleAccessible {
                position: count(at + 1),
                title,
                decision,
                disabled,
            })),
            gtk::accessible::Property::Description(&maker),
        ]);
        let sent = Sent {
            change: Change::Delete(at),
            expected: row.raw.clone(),
            label: name_of(row.label()),
        };
        self.add_rule_controls(&widget, &sent, disabled, at, rules, can_edit, row.target);
        widget
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "each fact of the rule decides one control"
    )]
    fn add_rule_controls(
        &self,
        widget: &adw::ExpanderRow,
        sent: &Sent,
        disabled: bool,
        at: usize,
        rules: usize,
        can_edit: bool,
        target: Option<Target>,
    ) {
        let switch = gtk::Switch::builder()
            .active(!disabled)
            .sensitive(can_edit)
            .valign(gtk::Align::Center)
            .tooltip_text(words(if disabled {
                Fixed::DisabledHint
            } else {
                Fixed::EnabledHint
            }))
            .build();
        switch.update_property(&[gtk::accessible::Property::Label(&page_words(
            Presets::RuleEnabled {
                device: sent.label.clone(),
            },
        ))]);
        let me = self.me.clone();
        let edit = sent.clone();
        // every edit, a refused one too, shows the list again, so the switch shows what is stored
        switch.connect_active_notify(move |switch| {
            if let Some(editor) = me.upgrade() {
                editor.send(Change::Enabled(at, switch.is_active()), &edit, false);
            }
        });
        widget.add_suffix(&switch);
        for (up, icon, fixed, hint, enabled) in [
            (
                true,
                "go-up-symbolic",
                Fixed::MoveUp,
                Fixed::MoveUpHint,
                at > 0,
            ),
            (
                false,
                "go-down-symbolic",
                Fixed::MoveDown,
                Fixed::MoveDownHint,
                at + 1 < rules,
            ),
        ] {
            let button = icon_button(icon, fixed, hint);
            button.set_sensitive(can_edit && enabled);
            let me = self.me.clone();
            let edit = sent.clone();
            button.connect_clicked(move |_| {
                if let Some(editor) = me.upgrade() {
                    editor.send(Change::Move(at, up), &edit, false);
                }
            });
            widget.add_suffix(&button);
        }
        widget.add_suffix(&self.rule_menu(widget, sent, at, can_edit, target));
    }

    /// Change to Allow, Block or Reject, and Delete, on an action group of the rule's row.
    fn rule_menu(
        &self,
        widget: &adw::ExpanderRow,
        sent: &Sent,
        at: usize,
        can_edit: bool,
        target: Option<Target>,
    ) -> gtk::MenuButton {
        let group = gio::SimpleActionGroup::new();
        let current = match target {
            Some(Target::Allow) => "allow",
            Some(Target::Block) => "block",
            Some(Target::Reject) => "reject",
            _ => "",
        };
        let change = gio::SimpleAction::new_stateful(
            "target",
            Some(glib::VariantTy::STRING),
            &current.to_variant(),
        );
        change.set_enabled(can_edit);
        let me = self.me.clone();
        let edit = sent.clone();
        change.connect_activate(move |_, value| {
            let keyword = match value.and_then(glib::Variant::str) {
                Some("allow") => "allow",
                Some("block") => "block",
                _ => "reject",
            };
            if let Some(editor) = me.upgrade() {
                editor.send(Change::Target(at, keyword), &edit, false);
            }
        });
        group.add_action(&change);
        let delete = gio::SimpleAction::new("delete", None);
        delete.set_enabled(can_edit);
        let me = self.me.clone();
        let edit = sent.clone();
        delete.connect_activate(move |_, _| {
            if let Some(editor) = me.upgrade() {
                editor.ask_delete(&edit);
            }
        });
        group.add_action(&delete);
        widget.insert_action_group("rule", Some(&group));
        let targets = gio::Menu::new();
        for (fixed, keyword) in [
            (Fixed::Allow, "allow"),
            (Fixed::Block, "block"),
            (Fixed::Reject, "reject"),
        ] {
            targets.append(
                Some(&show_words(fixed)),
                Some(&format!("rule.target::{keyword}")),
            );
        }
        let menu = gio::Menu::new();
        menu.append_submenu(Some(&show_words(Fixed::ChangeTo)), &targets);
        menu.append(Some(&show_words(Fixed::DeleteAsks)), Some("rule.delete"));
        more_button(&menu)
    }

    /// Sends `change` of the rule `like` names; one edit at a time.
    fn send(&self, change: Change, like: &Sent, confirmed: bool) {
        if self.waiting.get().is_some() {
            self.refresh();
            return;
        }
        let sent = Sent {
            change,
            expected: like.expected.clone(),
            label: like.label.clone(),
        };
        let request = EditRequest::new(
            self.id.clone(),
            sent.change.edit(),
            sent.expected.clone(),
            confirmed,
        );
        self.waiting.set(Some(request.tag));
        self.sent.replace(Some(sent));
        session::with(|session| session.edit_preset(request));
        self.refresh();
    }

    /// An edit of a preset ended: the editor's, when it is the one it waits for.
    pub fn edited(&self, tag: u64, action: Action, answer: &Answer, names: &[String]) {
        if self.waiting.get() != Some(tag) {
            return;
        }
        self.waiting.set(None);
        self.refresh();
        let window = self
            .page()
            .and_then(|page| page.root())
            .and_downcast::<Window>();
        let said = answer.message.as_ref().map(text::plain);
        match answer.problem {
            None if action == Action::Text => {
                self.load_text();
                self.refresh_text();
                if let Some(window) = window {
                    window.toast(&words(if self.is_active() {
                        Fixed::SavedActive
                    } else {
                        Fixed::SavedInactive
                    }));
                }
            }
            None => {}
            Some(Problem::Lockout) => self.ask_lockout(names),
            Some(Problem::AtEdge) => {
                if let (Some(window), Some(said)) = (window, said) {
                    window.toast(&said);
                }
            }
            Some(_) => {
                if let (Some(window), Some(said)) = (window, said) {
                    window.alert(&said);
                }
            }
        }
    }

    /// Asks before an edit that would leave no keyboard or mouse, and sends it again confirmed.
    fn ask_lockout(&self, names: &[String]) {
        let Some(sent) = self.sent.borrow().clone() else {
            return;
        };
        let (title, body, parent) = if matches!(sent.change, Change::Text(_)) {
            (
                Message::LockoutPresetTextTitle,
                Message::LockoutPresetText {
                    names: names.to_vec(),
                },
                self.over_text(),
            )
        } else {
            (
                Message::lockout_change_title(
                    sent.change.action(),
                    matches!(sent.change, Change::Enabled(_, true)),
                ),
                Message::LockoutChange {
                    device: sent.label.clone(),
                    names: names.to_vec(),
                },
                self.over(),
            )
        };
        let dialog = alert(
            &text::plain(&title),
            Some(&text::plain(&body)),
            "confirm",
            &show_words(sent.change.anyway()),
            false,
        );
        let me = self.me.clone();
        dialog.connect_response(Some("confirm"), move |_, _| {
            if let Some(editor) = me.upgrade() {
                editor.send(sent.change.clone(), &sent, true);
            }
        });
        dialog.present(parent.as_ref());
    }

    /// Asks before deleting the rule `sent` names.
    fn ask_delete(&self, sent: &Sent) {
        let dialog = alert(
            &words(Fixed::DeleteRuleTitle),
            Some(&page_words(Presets::DeleteRuleText {
                device: sent.label.clone(),
            })),
            "delete",
            &show_words(Fixed::Delete),
            false,
        );
        let me = self.me.clone();
        let sent = sent.clone();
        dialog.connect_response(Some("delete"), move |_, _| {
            if let Some(editor) = me.upgrade() {
                editor.send(sent.change.clone(), &sent, false);
            }
        });
        dialog.present(self.over().as_ref());
    }

    /// Add rule: the rule Allow always writes for a connected device, or a typed one, added last.
    fn ask_add(&self) {
        let devices = self
            .page()
            .and_then(|page| page.root())
            .and_downcast::<Window>()
            .map_or_default(|window| window.device_rows());
        let connected = self.page().is_some_and(|page| page.connected());
        let form = AddForm::build(&devices, connected);
        let dialog = alert(
            &words(Fixed::AddRuleTitle),
            None,
            "add",
            &show_words(Fixed::Add),
            true,
        );
        dialog.set_extra_child(Some(&form.content));
        let form = Rc::new(form);
        let check = glib::clone!(
            #[weak]
            dialog,
            #[strong]
            form,
            move || dialog.set_response_enabled("add", form.check())
        );
        check();
        let again = check.clone();
        form.typed.connect_toggled(move |_| again());
        let again = check.clone();
        form.rule.connect_changed(move |_| again());
        form.devices.connect_selected_notify(move |_| check());
        let me = self.me.clone();
        let handles: Vec<(u32, String)> = devices
            .iter()
            .map(|device| (device.handle.0, device.label().to_owned()))
            .collect();
        dialog.connect_response(Some("add"), move |_, _| {
            let Some(editor) = me.upgrade() else {
                return;
            };
            let blank = Sent {
                change: Change::Delete(0),
                expected: String::new(),
                label: name_of(""),
            };
            if form.typed.is_active() {
                editor.send(Change::AddRule(form.rule.text().to_string()), &blank, false);
            } else if let Some((handle, label)) =
                handles.get(usize::try_from(form.devices.selected()).unwrap_or(usize::MAX))
            {
                let named = Sent {
                    label: label.clone(),
                    ..blank
                };
                editor.send(
                    Change::AddDevice(*handle, form.only_port.is_active()),
                    &named,
                    false,
                );
            }
        });
        dialog.present(self.over().as_ref());
    }

    fn build_text(&self) -> TextDialog {
        let save = gtk::Button::builder()
            .label(show_words(Fixed::Save))
            .use_underline(true)
            .tooltip_text(words(Fixed::SaveTextHint))
            .css_classes(["suggested-action"])
            .build();
        let menu = more_button(&gio::Menu::new());
        let (gone, changed, problem) = (banner(), banner(), banner());
        gone.set_title(&words(Fixed::PresetGone));
        problem.set_button_label(Some(&show_words(Fixed::GoToError)));
        let explained = wrapped(&words(Fixed::TextExplained));
        explained.add_css_class("dimmed");
        explained.set_margin_top(12);
        explained.set_margin_start(12);
        explained.set_margin_end(12);
        let view = gtk::TextView::builder()
            .monospace(true)
            .wrap_mode(gtk::WrapMode::None)
            .top_margin(12)
            .bottom_margin(12)
            .left_margin(12)
            .right_margin(12)
            .build();
        view.update_property(&[gtk::accessible::Property::Label(&words(
            Fixed::RuleTextAccessible,
        ))]);
        let scrolled = gtk::ScrolledWindow::builder()
            .vexpand(true)
            .child(&view)
            .build();
        let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
        content.append(&explained);
        content.append(&scrolled);
        let dialog = editor_dialog(
            &[&gone, &changed, &problem],
            &[menu.upcast_ref(), save.upcast_ref()],
            &content,
        );
        let text = TextDialog {
            dialog,
            gone,
            changed,
            problem,
            explained,
            view,
            save,
            menu,
            actions: gio::SimpleActionGroup::new(),
            original: RefCell::new(String::new()),
            at: Cell::new((0, 0)),
            valid: Cell::new(true),
        };
        self.wire_text(&text);
        text
    }

    fn wire_text(&self, text: &TextDialog) {
        let me = self.me.clone();
        let on = move |run: fn(&Self)| {
            let me = me.clone();
            move || {
                if let Some(editor) = me.upgrade() {
                    run(&editor);
                }
            }
        };
        let save = on(|editor| editor.save_text(false));
        text.save.connect_clicked(move |_| save());
        let changed = on(Self::refresh_text);
        text.view.buffer().connect_changed(move |_| changed());
        let go = on(Self::go_to_problem);
        text.problem.connect_button_clicked(move |_| go());
        let attempt = on(Self::ask_discard);
        text.dialog.connect_close_attempt(move |_| attempt());
        let closed = on(|editor| {
            editor.text.replace(None);
            editor.closed();
        });
        text.dialog.connect_closed(move |_| closed());
        let actions = &text.actions;
        for (name, run) in [
            (
                "discard",
                on(|editor| {
                    editor.load_text();
                    editor.refresh_text();
                }),
            ),
            ("apply", on(Self::apply)),
        ] {
            let action = gio::SimpleAction::new(name, None);
            action.connect_activate(move |_, _| run());
            actions.add_action(&action);
        }
        text.dialog.insert_action_group("text", Some(actions));
    }

    /// The text as the preset holds it now, in place of what was typed.
    fn load_text(&self) {
        let now = self
            .page()
            .and_then(|page| page.view())
            .map_or_default(|view| view.text_of(&self.id));
        let text = self.text.borrow();
        if let Some(text) = text.as_ref() {
            text.original.replace(now.clone());
            text.view.buffer().set_text(&now);
        }
    }

    fn typed(text: &TextDialog) -> String {
        let buffer = text.view.buffer();
        buffer
            .text(&buffer.start_iter(), &buffer.end_iter(), false)
            .to_string()
    }

    fn refresh_text(&self) {
        let text = self.text.borrow();
        let Some(dialog) = text.as_ref() else {
            return;
        };
        let typed = Self::typed(dialog);
        let found = self
            .page()
            .and_then(|page| page.view())
            .and_then(|view| view.rules(&self.id));
        let name = found.as_ref().map_or_default(|found| found.name.clone());
        dialog.dialog.set_title(&if found.is_some() {
            page_words(Presets::RuleTextOf {
                preset: name.clone(),
            })
        } else {
            words(Fixed::RuleTextTitle)
        });
        dialog.gone.set_revealed(found.is_none());
        dialog.explained.set_visible(found.is_some());
        dialog.view.set_sensitive(found.is_some());
        let changed = typed != *dialog.original.borrow();
        let modified = found.is_some() && self.active_modified();
        dialog
            .changed
            .set_title(&page_words(Presets::ChangedActive { preset: name }));
        dialog.changed.set_revealed(modified && !changed);
        let problem = text_problem(&typed);
        let said = problem
            .as_ref()
            .and_then(|problem| Message::edit_error(&problem.error, true))
            .map_or_default(|message| text::plain(&message));
        dialog.problem.set_title(&said);
        dialog.problem.set_revealed(problem.is_some());
        let at = problem
            .as_ref()
            .map_or((0, 0), |problem| (problem.line, problem.column));
        dialog.at.set(at);
        dialog
            .problem
            .set_button_label((at.0 > 0).then(|| show_words(Fixed::GoToError)).as_deref());
        dialog.valid.set(problem.is_none());
        dialog.save.set_sensitive(
            found.is_some() && changed && problem.is_none() && self.waiting.get().is_none(),
        );
        dialog.dialog.set_can_close(!changed);
        let menu = gio::Menu::new();
        menu.append(
            Some(&show_words(Fixed::DiscardChangesNow)),
            Some("text.discard"),
        );
        if modified {
            menu.append(Some(&show_words(Fixed::ApplyAsks)), Some("text.apply"));
        }
        dialog.menu.set_menu_model(Some(&menu));
        let unreadable = found.as_ref().map_or(0, |found| found.unreadable);
        set_enabled(&dialog.actions, "discard", changed);
        set_enabled(
            &dialog.actions,
            "apply",
            !changed && self.can_apply(unreadable),
        );
    }

    /// Saves the typed text in the preset; `confirmed`: the user saw the lock-out.
    fn save_text(&self, confirmed: bool) {
        let Some((typed, original)) = self
            .text
            .borrow()
            .as_ref()
            .map(|text| (Self::typed(text), text.original.borrow().clone()))
        else {
            return;
        };
        let like = Sent {
            change: Change::Text(String::new()),
            expected: original,
            label: String::new(),
        };
        self.send(Change::Text(typed), &like, confirmed);
    }

    /// Puts the cursor where the parser stopped.
    fn go_to_problem(&self) {
        let text = self.text.borrow();
        let Some(text) = text.as_ref() else {
            return;
        };
        let (line, column) = text.at.get();
        let buffer = text.view.buffer();
        let line = i32::try_from(line.saturating_sub(1)).unwrap_or(i32::MAX);
        let column = i32::try_from(column.saturating_sub(1)).unwrap_or(i32::MAX);
        if let Some(mut at) = buffer
            .iter_at_line_offset(line, column)
            .or_else(|| buffer.iter_at_line(line))
        {
            buffer.place_cursor(&at);
            text.view.scroll_to_iter(&mut at, 0.1, false, 0.0, 0.0);
        }
        text.view.grab_focus();
    }

    /// Closing with changes not saved asks first.
    fn ask_discard(&self) {
        let dialog = alert(
            &words(Fixed::DiscardYoursTitle),
            Some(&words(Fixed::DiscardText)),
            "discard",
            &show_words(Fixed::Discard),
            false,
        );
        let me = self.me.clone();
        dialog.connect_response(Some("discard"), move |_, _| {
            let Some(editor) = me.upgrade() else {
                return;
            };
            let open = editor
                .text
                .borrow()
                .as_ref()
                .map(|text| text.dialog.clone());
            if let Some(open) = open {
                open.force_close();
            }
        });
        dialog.present(self.over_text().as_ref());
    }
}

/// Enables or disables the action `name` of `group`.
fn set_enabled(group: &gio::SimpleActionGroup, name: &str, enabled: bool) {
    if let Some(action) = group
        .lookup_action(name)
        .and_downcast::<gio::SimpleAction>()
    {
        action.set_enabled(enabled);
    }
}

/// The form of Add rule.
struct AddForm {
    content: gtk::Box,
    typed: gtk::CheckButton,
    devices: adw::ComboRow,
    only_port: gtk::CheckButton,
    rule: gtk::Entry,
    problem: gtk::Label,
    has_devices: bool,
}

impl AddForm {
    fn build(devices: &[usbguard_gui_core::devices::Row], connected: bool) -> Self {
        let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
        content.append(&wrapped(&words(Fixed::AddedLast)));
        let from_device = gtk::CheckButton::builder()
            .label(show_words(Fixed::FromDevice))
            .use_underline(true)
            .sensitive(connected)
            .build();
        content.append(&from_device);
        let names: Vec<&str> = devices
            .iter()
            .map(usbguard_gui_core::devices::Row::label)
            .collect();
        let list = adw::ComboRow::builder()
            .title(words(Fixed::Device))
            .model(&gtk::StringList::new(&names))
            .build();
        list.upcast_ref::<gtk::Widget>()
            .update_property(&[gtk::accessible::Property::Label(&words(
                Fixed::DeviceAccessible,
            ))]);
        let rows = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .css_classes(["boxed-list"])
            .build();
        rows.append(&list);
        content.append(&rows);
        let only_port = gtk::CheckButton::builder()
            .label(show_words(Fixed::OnlyPort))
            .use_underline(true)
            .build();
        content.append(&only_port);
        let typed = gtk::CheckButton::builder()
            .label(show_words(Fixed::TypeRule))
            .use_underline(true)
            .group(&from_device)
            .build();
        content.append(&typed);
        let rule = gtk::Entry::builder()
            .placeholder_text(words(Fixed::RulePlaceholder))
            .activates_default(true)
            .css_classes(["monospace"])
            .build();
        rule.update_property(&[gtk::accessible::Property::Label(&words(
            Fixed::RuleAccessible,
        ))]);
        content.append(&rule);
        let problem = wrapped("");
        problem.add_css_class("error");
        content.append(&problem);
        let has_devices = connected && !devices.is_empty();
        from_device.set_active(has_devices);
        typed.set_active(!has_devices);
        Self {
            content,
            typed,
            devices: list,
            only_port,
            rule,
            problem,
            has_devices,
        }
    }

    /// Whether the form can be added, showing why a typed rule cannot.
    fn check(&self) -> bool {
        let typed = self.typed.is_active();
        self.devices.set_sensitive(!typed);
        self.only_port.set_sensitive(!typed);
        self.rule.set_sensitive(typed);
        let rule = self.rule.text();
        let problem = typed.then(|| rule_problem(&rule)).flatten();
        let said = problem
            .as_ref()
            .filter(|_| !rule.is_empty())
            .and_then(|error| Message::edit_error(error, false))
            .map_or_default(|message| text::plain(&message));
        self.problem.set_label(&said);
        self.problem.set_visible(!said.is_empty());
        if typed {
            problem.is_none()
        } else {
            self.has_devices && self.devices.selected() != gtk::INVALID_LIST_POSITION
        }
    }
}

#[cfg(test)]
impl Editor {
    /// The rules dialog's title and rows' titles, and whether the text dialog is open with a problem shown.
    pub fn state(&self) -> (Option<(String, Vec<String>)>, Option<bool>) {
        let rules = self.rules.borrow().as_ref().map(|rules| {
            let mut titles = Vec::new();
            let mut child = rules.list.first_child();
            while let Some(widget) = child {
                if let Some(row) = widget.downcast_ref::<adw::ExpanderRow>() {
                    titles.push(row.title().to_string());
                }
                child = widget.next_sibling();
            }
            (rules.dialog.title().to_string(), titles)
        });
        let text = self
            .text
            .borrow()
            .as_ref()
            .map(|text| text.problem.is_revealed());
        (rules, text)
    }

    /// Types `words` as the whole text.
    pub fn type_text(&self, words: &str) {
        if let Some(text) = self.text.borrow().as_ref() {
            text.view.buffer().set_text(words);
        }
    }
}
