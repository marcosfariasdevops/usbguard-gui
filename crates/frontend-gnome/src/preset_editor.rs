//! The editor of one preset, at parity with the KDE pages of a preset's rules and its text: the rules in the order
//! `USBGuard` decides in, each with the Enabled switch, Change to, Move up and down and Delete, and Add rule from a
//! connected device or typed; and the whole preset as rule text, with the line, column and word of an error. Each is
//! a dialog over the Presets page. The edits are the session's (`EditRequest`), which reads the connected devices for
//! the lock-out guard first; how a typed rule or text is judged and what the text, a rule's row and Add rule's form
//! offer at each moment are core's and the session's (`TextEditor`, `PresetRules::offer`, `AddForm`). The
//! editor keeps the tag of the edit it waits for, so the Ports page and the editor do not take each other's answers.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use adw::prelude::*;
use gtk::{gio, glib};
use usbguard_gui_core::editor::{
    Action, AddChoice, AddForm as Form, AddState, Allowed, Edit, RuleOffer, TextEditor, changes_to,
};
use usbguard_gui_core::rule::Target;
use usbguard_gui_core::rules_view::Row;
use usbguard_gui_core::text::pages::presets::{Fixed, Page as Presets};
use usbguard_gui_core::text::{Message, Question, RowText, RulePage};
use usbguard_gui_session::{
    Answer, Asking, DeviceHandle, EditChange, EditRequest, PresetRules, Session,
};

use crate::preset_review::{
    alert, count, escaped, more_button, page_words, show_words, with_placeholder, words, wrapped,
};
use crate::presets::PresetsPage;
use crate::session;
use crate::text;
use crate::window::Window;

/// What an edit is made from: the rule as it was stored (the whole text for an edit of the text, nothing for a rule
/// that is added), the rule's own label as its row has it (the device's for a rule that is added, none for the text),
/// which the session names the rule by in its question, and how a sentence names the rule.
#[derive(Clone, Debug)]
struct Origin {
    expected: String,
    rule: String,
    label: String,
}

impl Origin {
    /// What a rule that is added is made from: nothing stored, and the name of the device it is for (none for a
    /// typed rule).
    fn added(device: &str) -> Self {
        Self {
            expected: String::new(),
            rule: device.to_owned(),
            label: name_of(device),
        }
    }
}

/// The key of Save in the text of a preset. The dialog holds its own shortcut: the window's accelerators look an
/// action up from the window, and the `text` group is the dialog's.
pub const SAVE_KEY: &str = "<Control>s";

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
    /// The text as saved when the dialog loaded it or saved it last, and what is typed over it.
    editor: RefCell<TextEditor>,
    /// Where the parser stopped, line and column from 1, when it has a place.
    at: Cell<Option<(usize, usize)>>,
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
    /// The last edit sent.
    sent: RefCell<Option<EditChange>>,
    /// The session's question before an edit that would leave no keyboard or mouse, while it is open.
    question: RefCell<Option<crate::question::Open>>,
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
    text::row(&RowText::rule_in_sentence(label, RulePage::Preset))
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
            question: RefCell::new(None),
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

    /// Leaves the editor and asks to apply the preset.
    fn apply(&self) {
        self.close();
        if let Some(page) = self.page() {
            page.start_apply(&self.id);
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
        // whether an edit reads the devices, whether the rules can be edited, whether it is the active preset the
        // rules moved away from and whether Apply can be asked are the session's
        dialog
            .busy
            .set_revealed(found.as_ref().is_some_and(|found| found.checking));
        let modified = found.as_ref().is_some_and(|found| found.modified);
        let can_apply = found.as_ref().is_some_and(|found| found.can_apply);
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
        let can_edit = found.as_ref().is_some_and(|found| found.can_edit);
        dialog.add.set_sensitive(can_edit);
        // what each row offers is the session's
        let offers: Vec<RuleOffer> = found
            .as_ref()
            .map_or_default(|found| (0..found.rows.len()).map(|at| found.offer(at)).collect());
        let menu = gio::Menu::new();
        menu.append(Some(&show_words(Fixed::EditAsText)), Some("editor.text"));
        if modified {
            menu.append(Some(&show_words(Fixed::ApplyAsks)), Some("editor.apply"));
        }
        dialog.menu.set_menu_model(Some(&menu));
        set_enabled(&dialog.actions, "apply", can_apply);
        set_enabled(&dialog.actions, "text", found.is_some());
        dialog.order.set_visible(found.is_some());
        dialog.list.remove_all();
        let rows = found.map_or_default(|found| found.rows);
        for (at, ((row, disabled), offer)) in rows.iter().zip(&offers).enumerate() {
            dialog
                .list
                .append(&self.rule_row(row, *disabled, at, offer));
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
        offer: &RuleOffer,
    ) -> adw::ExpanderRow {
        let title = text::row(&RowText::rule_title(row, RulePage::Preset));
        // what the rule does and the facts in its line are core's
        let decision = text::plain(&Message::preset_rule_decision(row));
        let second = text::row(&RowText::rule_maker(row, RulePage::Preset));
        let details = Message::preset_rule_details(row, disabled)
            .as_ref()
            .map_or_default(text::plain);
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
            gtk::accessible::Property::Label(&text::plain(&Message::preset_rule_accessible(
                row,
                at + 1,
                disabled,
            ))),
            gtk::accessible::Property::Description(&row.maker()),
        ]);
        let from = Origin {
            expected: row.raw.clone(),
            rule: row.label().to_owned(),
            label: name_of(row.label()),
        };
        self.add_rule_controls(&widget, &from, disabled, at, offer);
        widget
    }

    fn add_rule_controls(
        &self,
        widget: &adw::ExpanderRow,
        from: &Origin,
        disabled: bool,
        at: usize,
        offer: &RuleOffer,
    ) {
        let switch = gtk::Switch::builder()
            .active(!disabled)
            .sensitive(offer.edit)
            .valign(gtk::Align::Center)
            .tooltip_text(words(if disabled {
                Fixed::DisabledHint
            } else {
                Fixed::EnabledHint
            }))
            .build();
        switch.update_property(&[gtk::accessible::Property::Label(&page_words(
            Presets::RuleEnabled {
                device: from.label.clone(),
            },
        ))]);
        let me = self.me.clone();
        let edit = from.clone();
        // every edit, a refused one too, shows the list again, so the switch shows what is stored
        switch.connect_active_notify(move |switch| {
            if let Some(editor) = me.upgrade() {
                let enabled = switch.is_active();
                editor.send(EditChange::Rule(Edit::SetEnabled { at, enabled }), &edit);
            }
        });
        widget.add_suffix(&switch);
        for (up, icon, fixed, hint, enabled) in [
            (
                true,
                "go-up-symbolic",
                Fixed::MoveUp,
                Fixed::MoveUpHint,
                offer.move_up,
            ),
            (
                false,
                "go-down-symbolic",
                Fixed::MoveDown,
                Fixed::MoveDownHint,
                offer.move_down,
            ),
        ] {
            let button = icon_button(icon, fixed, hint);
            button.set_sensitive(enabled);
            let me = self.me.clone();
            let edit = from.clone();
            button.connect_clicked(move |_| {
                if let Some(editor) = me.upgrade() {
                    editor.send(EditChange::Rule(Edit::moved(at, up)), &edit);
                }
            });
            widget.add_suffix(&button);
        }
        widget.add_suffix(&self.rule_menu(widget, from, at, offer));
    }

    /// Change to Allow, Block or Reject, and Delete, on an action group of the rule's row.
    fn rule_menu(
        &self,
        widget: &adw::ExpanderRow,
        from: &Origin,
        at: usize,
        offer: &RuleOffer,
    ) -> gtk::MenuButton {
        let group = gio::SimpleActionGroup::new();
        // the action's state and its menu items name a target by its keyword in the rule language
        let current = offer
            .targets
            .iter()
            .find(|choice| choice.chosen)
            .map_or("", |choice| choice.target.keyword());
        let change = gio::SimpleAction::new_stateful(
            "target",
            Some(glib::VariantTy::STRING),
            &current.to_variant(),
        );
        change.set_enabled(offer.edit);
        let me = self.me.clone();
        let edit = from.clone();
        change.connect_activate(move |_, value| {
            // only a target Change to offers: `match` and `device` are keywords too, and decide nothing
            let target = value
                .and_then(glib::Variant::str)
                .and_then(Target::from_keyword)
                .filter(|target| changes_to(*target));
            if let (Some(editor), Some(target)) = (me.upgrade(), target) {
                editor.send(EditChange::Rule(Edit::SetTarget { at, target }), &edit);
            }
        });
        group.add_action(&change);
        let delete = gio::SimpleAction::new("delete", None);
        delete.set_enabled(offer.edit);
        let me = self.me.clone();
        let edit = from.clone();
        delete.connect_activate(move |_, _| {
            if let Some(editor) = me.upgrade() {
                editor.ask_delete(at, &edit);
            }
        });
        group.add_action(&delete);
        widget.insert_action_group("rule", Some(&group));
        let targets = gio::Menu::new();
        for choice in &offer.targets {
            targets.append(
                Some(&text::show(&choice.words)),
                Some(&format!("rule.target::{}", choice.target.keyword())),
            );
        }
        let menu = gio::Menu::new();
        menu.append_submenu(Some(&show_words(Fixed::ChangeTo)), &targets);
        menu.append(Some(&show_words(Fixed::DeleteAsks)), Some("rule.delete"));
        more_button(&menu)
    }

    /// Sends `change`, made from what `from` says; one edit at a time. One that would leave no keyboard or mouse
    /// waits for the answer to the session's question.
    fn send(&self, change: EditChange, from: &Origin) {
        if self.waiting.get().is_some() {
            self.refresh();
            return;
        }
        let request = EditRequest::new(
            self.id.clone(),
            change.clone(),
            from.expected.clone(),
            from.rule.clone(),
        );
        self.waiting.set(Some(request.tag));
        self.sent.replace(Some(change));
        session::with(|session| session.edit_preset(request));
        self.refresh();
    }

    /// Whether the editor sent an edit and waits for its end.
    pub fn is_waiting(&self) -> bool {
        self.waiting.get().is_some()
    }

    /// An edit of a preset ended: the editor's, when it is the one it waits for.
    pub fn edited(&self, tag: u64, action: Action, answer: &Answer) {
        if self.waiting.get() != Some(tag) {
            return;
        }
        self.waiting.set(None);
        self.refresh();
        let window = self
            .page()
            .and_then(|page| page.root())
            .and_downcast::<Window>();
        // whether the text is loaded again is core's: once its own save went through
        let stored = self.stored_text();
        let reloaded = self.text.borrow().as_ref().is_some_and(|text| {
            text.editor
                .borrow_mut()
                .edited(action, answer.is_done(), &stored)
        });
        if reloaded {
            self.show_typed();
            self.refresh_text();
        }
        // one the user cancelled at the session's question has nothing to tell
        if let (Some(window), Some(message)) = (window, answer.message.as_ref()) {
            // what the edit ended with and how it is told are the session's
            window.tell(&text::plain(message), answer.tone);
        }
    }

    /// The session's question before the edit sent, which would leave no keyboard or mouse, over the dialog the
    /// edit was made in.
    pub fn ask_lockout(&self, serial: u64, question: &Question) {
        crate::question::close(&self.question);
        let text = self
            .sent
            .borrow()
            .as_ref()
            .is_some_and(|change| change.action() == Action::Text);
        let parent = if text { self.over_text() } else { self.over() };
        let me = self.me.clone();
        let open = crate::question::dialog(Asking::Edit, serial, question, move || {
            if let Some(editor) = me.upgrade() {
                editor.question.take();
            }
        });
        open.dialog.present(parent.as_ref());
        self.question.replace(Some(open));
    }

    /// The session withdrew its question before an edit.
    pub fn withdraw_lockout(&self) {
        crate::question::close(&self.question);
    }

    /// Asks before deleting the rule at `at`, which `from` names.
    fn ask_delete(&self, at: usize, from: &Origin) {
        let dialog = alert(
            &words(Fixed::DeleteRuleTitle),
            Some(&page_words(Presets::DeleteRuleText {
                device: from.label.clone(),
            })),
            "delete",
            &show_words(Fixed::Delete),
            false,
        );
        let me = self.me.clone();
        let from = from.clone();
        dialog.connect_response(Some("delete"), move |_, _| {
            if let Some(editor) = me.upgrade() {
                editor.send(EditChange::Rule(Edit::Delete { at }), &from);
            }
        });
        dialog.present(self.over().as_ref());
    }

    /// Add rule: the rule Allow always writes for a connected device, or a typed one, added last.
    fn ask_add(&self) {
        let (devices, connected) = self
            .page()
            .and_then(|page| page.view())
            .map_or_default(|view| (view.devices, view.connected));
        let allowed = self
            .page()
            .and_then(|page| page.view())
            .and_then(|view| view.rules(&self.id))
            .as_ref()
            .map_or_default(PresetRules::allowed);
        let form = AddForm::build(&devices, connected, allowed);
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
            move || dialog.set_response_enabled("add", form.check().add)
        );
        check();
        let again = check.clone();
        form.typed.connect_toggled(move |_| again());
        let again = check.clone();
        form.rule.connect_changed(move |_| again());
        form.devices.connect_selected_notify(move |_| check());
        let me = self.me.clone();
        let handles: Vec<(DeviceHandle, String)> = devices
            .iter()
            .map(|device| (device.handle, device.label().to_owned()))
            .collect();
        dialog.connect_response(Some("add"), move |_, _| {
            let Some(editor) = me.upgrade() else {
                return;
            };
            // what Add sends is core's, from the form as the user left it
            match form.form.borrow().choice() {
                Some(AddChoice::Typed(rule)) => {
                    editor.send(EditChange::Add(rule), &Origin::added(""));
                }
                Some(AddChoice::Device(at)) => {
                    if let Some((handle, label)) = handles.get(at) {
                        let change = EditChange::Device {
                            handle: *handle,
                            only_port: form.only_port.is_active(),
                        };
                        editor.send(change, &Origin::added(label));
                    }
                }
                None => {}
            }
        });
        dialog.present(self.over().as_ref());
    }

    fn build_text(&self) -> TextDialog {
        let save = gtk::Button::builder()
            .label(show_words(Fixed::Save))
            .use_underline(true)
            .tooltip_text(text::with_key(
                Message::Fixed(usbguard_gui_core::text::pages::Fixed::Presets(
                    Fixed::SaveTextHint,
                )),
                SAVE_KEY,
            ))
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
        content.append(&with_placeholder(&view, &scrolled));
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
            editor: RefCell::new(TextEditor::default()),
            at: Cell::new(None),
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
        let save = on(Self::save_text);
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
            // as the KDE page: the preset files are read again, so a change on disk shows, and the text is what is
            // stored now; the one the session sends after the read replaces it ([`Self::refresh_text`])
            (
                "discard",
                on(|editor| {
                    session::with(Session::reload_presets);
                    editor.load_text();
                    editor.refresh_text();
                }),
            ),
            ("save", on(Self::save_text)),
            ("apply", on(Self::apply)),
        ] {
            let action = gio::SimpleAction::new(name, None);
            action.connect_activate(move |_, _| run());
            actions.add_action(&action);
        }
        text.dialog.insert_action_group("text", Some(actions));
        let keys = gtk::ShortcutController::new();
        keys.set_scope(gtk::ShortcutScope::Local);
        keys.add_shortcut(gtk::Shortcut::new(
            gtk::ShortcutTrigger::parse_string(SAVE_KEY),
            Some(gtk::NamedAction::new("text.save")),
        ));
        text.dialog.add_controller(keys);
    }

    /// The preset's text as the session last gave it.
    fn stored_text(&self) -> String {
        self.page()
            .and_then(|page| page.view())
            .map_or_default(|view| view.text_of(&self.id))
    }

    /// The text as the preset holds it now, in place of what was typed.
    fn load_text(&self) {
        let stored = self.stored_text();
        if let Some(text) = self.text.borrow().as_ref() {
            text.editor.borrow_mut().load(&stored);
        }
        self.show_typed();
    }

    /// Puts what the editor holds as typed in the view.
    fn show_typed(&self) {
        let text = self.text.borrow();
        if let Some(text) = text.as_ref() {
            let typed = text.editor.borrow().typed().to_owned();
            text.view.buffer().set_text(&typed);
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
        // the preset's file changed while nothing was typed (or Discard read it again): the text is the new one
        if found.is_some() && typed == dialog.editor.borrow().original() {
            let stored = self.stored_text();
            if stored != typed {
                drop(text);
                self.load_text();
                self.refresh_text();
                return;
            }
        }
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
        // what the text offers now is core's, from what is typed and what the session says the preset allows
        dialog.editor.borrow_mut().set_typed(&typed);
        let allowed = found.as_ref().map_or_default(PresetRules::allowed);
        let state = dialog.editor.borrow().state(allowed);
        dialog
            .changed
            .set_title(&page_words(Presets::ChangedActive { preset: name }));
        dialog.changed.set_revealed(state.modified_notice);
        let said = state
            .problem_words()
            .map_or_default(|message| text::plain(&message));
        dialog.problem.set_title(&said);
        dialog.problem.set_revealed(state.problem.is_some());
        dialog.at.set(state.problem_at());
        dialog.problem.set_button_label(
            state
                .problem_at()
                .map(|_| show_words(Fixed::GoToError))
                .as_deref(),
        );
        dialog.save.set_sensitive(state.save);
        dialog.dialog.set_can_close(!state.changed);
        let menu = gio::Menu::new();
        menu.append(
            Some(&show_words(Fixed::DiscardChangesNow)),
            Some("text.discard"),
        );
        if allowed.modified {
            menu.append(Some(&show_words(Fixed::ApplyAsks)), Some("text.apply"));
        }
        dialog.menu.set_menu_model(Some(&menu));
        set_enabled(&dialog.actions, "discard", state.discard);
        set_enabled(&dialog.actions, "save", state.save);
        set_enabled(&dialog.actions, "apply", state.apply);
    }

    /// Saves the typed text in the preset.
    fn save_text(&self) {
        let Some((typed, original)) = self.text.borrow().as_ref().map(|text| {
            let editor = text.editor.borrow();
            (editor.typed().to_owned(), editor.original().to_owned())
        }) else {
            return;
        };
        let from = Origin {
            expected: original,
            rule: String::new(),
            label: String::new(),
        };
        self.send(EditChange::Text(typed), &from);
    }

    /// Puts the cursor where the parser stopped.
    fn go_to_problem(&self) {
        let text = self.text.borrow();
        let Some(text) = text.as_ref() else {
            return;
        };
        let Some((line, column)) = text.at.get() else {
            return;
        };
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

/// The form of Add rule: its widgets, and core's form they fill in.
struct AddForm {
    content: gtk::Box,
    from_device: gtk::CheckButton,
    typed: gtk::CheckButton,
    devices: adw::ComboRow,
    only_port: gtk::CheckButton,
    rule: gtk::Entry,
    problem: gtk::Label,
    form: RefCell<Form>,
    /// What the preset allows of its editor as the form opened.
    allowed: Allowed,
}

impl AddForm {
    fn build(
        devices: &[usbguard_gui_core::devices::Row],
        connected: bool,
        allowed: Allowed,
    ) -> Self {
        let form = Form::new(connected, devices.len());
        let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
        content.append(&wrapped(&words(Fixed::AddedLast)));
        let from_device = gtk::CheckButton::builder()
            .label(show_words(Fixed::FromDevice))
            .use_underline(true)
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
        // which way the form opens on is core's
        from_device.set_active(!form.typed);
        typed.set_active(form.typed);
        Self {
            content,
            from_device,
            typed,
            devices: list,
            only_port,
            rule,
            problem,
            form: RefCell::new(form),
            allowed,
        }
    }

    /// Takes in what the widgets hold and shows what core says the form offers now.
    fn check(&self) -> AddState {
        let state = {
            let mut form = self.form.borrow_mut();
            form.typed = self.typed.is_active();
            form.rule = self.rule.text().to_string();
            form.device = usize::try_from(self.devices.selected())
                .ok()
                .filter(|_| self.devices.selected() != gtk::INVALID_LIST_POSITION);
            form.state(self.allowed)
        };
        self.from_device.set_sensitive(state.from_device);
        self.devices.set_sensitive(state.device_fields);
        self.only_port.set_sensitive(state.device_fields);
        self.rule.set_sensitive(state.rule_field);
        let said = state.problem.as_ref().map_or_default(text::plain);
        self.problem.set_label(&said);
        self.problem.set_visible(state.problem.is_some());
        state
    }
}

#[cfg(test)]
impl Editor {
    /// The shortcut of the text dialog as its trigger and the action it runs, and the Save button's tooltip.
    pub fn save_shortcut(&self) -> Option<(String, String, String)> {
        let text = self.text.borrow();
        let text = text.as_ref()?;
        let controllers = text.dialog.observe_controllers();
        let keys = (0..controllers.n_items()).find_map(|at| {
            controllers
                .item(at)
                .and_downcast::<gtk::ShortcutController>()
        })?;
        let shortcut = keys.item(0).and_downcast::<gtk::Shortcut>()?;
        let action = shortcut.action().and_downcast::<gtk::NamedAction>()?;
        Some((
            shortcut.trigger()?.to_str().to_string(),
            action.action_name().to_string(),
            text.save.tooltip_text().unwrap_or_default().to_string(),
        ))
    }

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

    /// Chooses the target `keyword` under Change to, in the menu of the rule at `at`, as a click on the item does.
    pub fn choose_target(&self, at: i32, keyword: &str) {
        let row = self
            .rules
            .borrow()
            .as_ref()
            .and_then(|rules| rules.list.row_at_index(at));
        if let Some(row) = row {
            // why: the answer is whether the row has the action, which the edit sent then shows
            row.activate_action("rule.target", Some(&keyword.to_variant()))
                .ok();
        }
    }

    /// The edit the editor waits for the answer to.
    pub fn waiting(&self) -> Option<EditChange> {
        self.waiting.get()?;
        self.sent.borrow().clone()
    }

    /// Types `words` as the whole text.
    pub fn type_text(&self, words: &str) {
        if let Some(text) = self.text.borrow().as_ref() {
            text.view.buffer().set_text(words);
        }
    }
}
