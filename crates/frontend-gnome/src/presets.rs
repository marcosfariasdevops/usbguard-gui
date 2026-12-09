//! The Presets page (`ui/presets_page.blp`), at parity with the KDE page: the user's presets with the active one,
//! Modified, Unsaved changes, Not saved yet and Not reviewed, and the counts of broad and disabled rules; New,
//! Import, From connected devices, Rename (ADR 0022), Duplicate, Export and Delete; Apply with its review, Save into
//! preset and Re-apply preset; with the Helper, Save with what it changes, Save all and Discard changes (ADR 0020), and
//! without it the notice that the presets are not protected. A preset's rules and text are edited in
//! `preset_editor.rs`. What can be applied, what Save changes, which rules are broad and why a name is refused are
//! core's and the session's; the page shows what they hand it and forwards each change.

use adw::prelude::*;
use adw::subclass::prelude::*;
use gtk::{gio, glib};
use usbguard_gui_core::active::Review;
use usbguard_gui_core::presets::{ListRow, export_file_name};
use usbguard_gui_core::text::pages::app;
use usbguard_gui_core::text::pages::presets::{Fixed, Page as Presets};
use usbguard_gui_core::text::{Message, Question};
use usbguard_gui_session::{
    Answer, Asking, PresetAction, PresetsEvent, PresetsView, Session, StoreState,
};

use crate::preset_editor::Editor;
use crate::preset_review::{
    alert, apply_extra, broad, changes, count, escaped, more_button, page_words, scrolled,
    show_words, words, wrapped,
};
use crate::session;
use crate::text;
use crate::window::Window;

mod imp {
    use std::cell::RefCell;
    use std::rc::Rc;

    use adw::subclass::prelude::*;
    use gtk::glib;
    use usbguard_gui_session::PresetsView;

    #[derive(Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/marcosfarias/UsbguardGui/Gnome/presets_page.ui")]
    pub struct PresetsPage {
        #[template_child]
        pub busy: TemplateChild<adw::Banner>,
        #[template_child]
        pub store_problem: TemplateChild<adw::Banner>,
        #[template_child]
        pub problem: TemplateChild<adw::Banner>,
        #[template_child]
        pub new_preset: TemplateChild<gtk::Button>,
        #[template_child]
        pub import: TemplateChild<gtk::Button>,
        #[template_child]
        pub from_devices: TemplateChild<gtk::Button>,
        #[template_child]
        pub save_all: TemplateChild<gtk::Button>,
        #[template_child]
        pub unprotected: TemplateChild<gtk::Label>,
        #[template_child]
        pub notices: TemplateChild<gtk::ListBox>,
        #[template_child]
        pub list: TemplateChild<gtk::ListBox>,
        #[template_child]
        pub empty: TemplateChild<adw::StatusPage>,
        #[template_child]
        pub empty_new: TemplateChild<gtk::Button>,
        /// The presets as the session sent them last, with everything the page says and offers of them.
        pub view: RefCell<Option<PresetsView>>,
        /// The last review of applying a preset that went through, which Apply's question shows.
        pub review: RefCell<Option<(String, usbguard_gui_core::active::Review)>>,
        /// The session's question of Apply, while it is open.
        pub apply: RefCell<Option<crate::question::Open>>,
        /// The editor of a preset's rules and text, while it is open.
        pub editor: RefCell<Option<Rc<crate::preset_editor::Editor>>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for PresetsPage {
        const NAME: &'static str = "UsbguardGuiPresetsPage";
        type Type = super::PresetsPage;
        type ParentType = adw::Bin;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for PresetsPage {
        fn constructed(&self) {
            self.parent_constructed();
            self.obj().set_up();
        }
    }

    impl WidgetImpl for PresetsPage {}
    impl BinImpl for PresetsPage {}
}

glib::wrapper! {
    pub struct PresetsPage(ObjectSubclass<imp::PresetsPage>)
        @extends adw::Bin, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

/// What the name dialog does with the name it asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NameMode {
    New,
    Generate,
    Rename,
    Duplicate,
    SaveLive,
}

impl NameMode {
    /// The dialog's title and the word of the button that does it.
    const fn words(self) -> (Fixed, Fixed) {
        match self {
            Self::New => (Fixed::NewTitle, Fixed::Create),
            Self::Generate => (Fixed::GenerateTitle, Fixed::Generate),
            Self::Rename => (Fixed::RenameTitle, Fixed::Rename),
            Self::Duplicate => (Fixed::DuplicateTitle, Fixed::Duplicate),
            Self::SaveLive => (Fixed::SaveLiveTitle, Fixed::Save),
        }
    }
}

/// The icon of a preset's row, which its words go with: it is never told by the icon alone.
const fn row_icon(warning: bool, active: bool) -> &'static str {
    if warning {
        "dialog-warning-symbolic"
    } else if active {
        "object-select-symbolic"
    } else {
        "emblem-documents-symbolic"
    }
}

fn button(label: &str, tooltip: Option<&str>) -> gtk::Button {
    let button = gtk::Button::builder()
        .label(label)
        .use_underline(true)
        .valign(gtk::Align::Center)
        .build();
    button.set_tooltip_text(tooltip);
    button
}

impl PresetsPage {
    fn set_up(&self) {
        let imp = self.imp();
        imp.new_preset.set_label(&show_words(Fixed::NewPreset));
        imp.import.set_label(&show_words(Fixed::Import));
        imp.import.set_tooltip_text(Some(&words(Fixed::ImportHint)));
        imp.from_devices.set_label(&show_words(Fixed::FromDevices));
        imp.save_all.set_label(&show_words(Fixed::SaveAll));
        imp.save_all
            .set_tooltip_text(Some(&words(Fixed::SaveAllHint)));
        imp.unprotected.set_label(&words(Fixed::Unprotected));
        imp.empty.set_title(&words(Fixed::Empty));
        imp.empty
            .set_description(Some(&escaped(&words(Fixed::EmptyExplained))));
        imp.empty_new.set_label(&show_words(Fixed::NewPreset));
        imp.store_problem
            .set_button_label(Some(&text::app(app::Fixed::Retry)));
        imp.store_problem
            .connect_button_clicked(|_| session::with(Session::read_saved_presets));
        for button in [&imp.new_preset, &imp.empty_new] {
            button.connect_clicked(glib::clone!(
                #[weak(rename_to = page)]
                self,
                move |_| page.ask_name(NameMode::New, "", "")
            ));
        }
        imp.from_devices.connect_clicked(glib::clone!(
            #[weak(rename_to = page)]
            self,
            move |_| page.ask_name(NameMode::Generate, "", "")
        ));
        imp.import.connect_clicked(glib::clone!(
            #[weak(rename_to = page)]
            self,
            move |_| page.ask_import()
        ));
        imp.save_all.connect_clicked(glib::clone!(
            #[weak(rename_to = page)]
            self,
            move |_| page.ask_save_all()
        ));
        self.show();
    }

    /// One event of the session's about the presets.
    pub fn hear(&self, event: &PresetsEvent) {
        let imp = self.imp();
        match event {
            PresetsEvent::Library(view) => {
                imp.view.replace(Some(view.clone()));
                self.show();
            }
            // why: what the page shows of the active preset comes with the presets' view
            PresetsEvent::Active(_) => {}
            PresetsEvent::Done { action, id, answer } => self.done(*action, id, answer),
            PresetsEvent::Reviewed { id, answer, review } => {
                self.reviewed(id, answer, review.as_deref());
            }
            PresetsEvent::Applied { answer, .. } => self.applied(answer),
            PresetsEvent::ActiveSaved { answer, .. } => self.said(answer),
            PresetsEvent::Edited {
                tag,
                action,
                answer,
                ..
            } => {
                let editor = imp.editor.borrow().clone();
                if let Some(editor) = editor {
                    editor.edited(*tag, *action, answer);
                }
            }
        }
    }

    /// The presets as the session sent them last.
    pub fn view(&self) -> Option<PresetsView> {
        self.imp().view.borrow().clone()
    }

    /// Whether Save and Save All can be asked now, as the session says.
    fn can_save(&self) -> bool {
        self.imp()
            .view
            .borrow()
            .as_ref()
            .is_some_and(|view| view.can_save)
    }

    /// Whether the window lets a preset be applied now, as the session says.
    fn can_apply(&self) -> bool {
        self.imp()
            .view
            .borrow()
            .as_ref()
            .is_some_and(|view| view.can_apply)
    }

    /// Shows the presets, the notices and the editor as they are now.
    fn show(&self) {
        let imp = self.imp();
        let view = imp.view.borrow().clone();
        let view = view.as_ref();
        self.show_banners(view);
        imp.from_devices
            .set_sensitive(view.is_some_and(|view| view.can_generate));
        let unsaved = view.map_or(0, |view| view.presets.unsaved_count());
        imp.save_all.set_visible(unsaved > 0);
        imp.save_all
            .set_sensitive(view.is_some_and(|view| view.can_save));
        imp.unprotected
            .set_visible(view.is_some_and(|view| view.unprotected));
        self.show_notices(view);
        self.show_list(view);
        let editor = imp.editor.borrow().clone();
        if let Some(editor) = editor {
            editor.refresh();
        }
    }

    fn show_banners(&self, view: Option<&PresetsView>) {
        let imp = self.imp();
        let busy = view
            .and_then(|view| view.busy)
            .map(|busy| text::plain(&Message::presets_busy(busy)));
        imp.busy.set_title(busy.as_deref().unwrap_or_default());
        imp.busy.set_revealed(busy.is_some());
        let unreadable = view.is_some_and(|view| matches!(view.store, StoreState::Unreadable(_)));
        if unreadable {
            imp.store_problem
                .set_title(&text::plain(&Message::store_unreadable()));
        }
        imp.store_problem.set_revealed(unreadable);
        let problem = view.and_then(|view| {
            let path = view
                .presets
                .dir()
                .map_or_else(String::new, |dir| dir.display().to_string());
            view.presets
                .problem()
                .map(|problem| text::plain(&Message::directory_problem(problem, &path)))
        });
        imp.problem
            .set_title(problem.as_deref().unwrap_or_default());
        imp.problem.set_revealed(problem.is_some());
    }

    /// The active preset that no longer matches the rules `USBGuard` has, the offer to save the rules as a preset
    /// when none is active, and the broad rules of the preset just imported.
    fn show_notices(&self, view: Option<&PresetsView>) {
        let imp = self.imp();
        imp.notices.remove_all();
        if let Some(modified) = view.and_then(|view| view.modified.as_ref()) {
            let row = notice(
                &page_words(Presets::ActiveModified {
                    preset: modified.name.clone(),
                }),
                "dialog-warning-symbolic",
            );
            let save = button(
                &show_words(Fixed::SaveInto),
                Some(&words(Fixed::SaveIntoHint)),
            );
            save.set_sensitive(modified.can_save_into);
            save.connect_clicked(|_| session::with(Session::save_into_preset));
            let reapply = button(
                &show_words(Fixed::ReapplyPreset),
                Some(&words(Fixed::ReapplyHint)),
            );
            reapply.set_sensitive(view.is_some_and(|view| view.can_apply));
            let id = modified.id.clone();
            reapply.connect_clicked(glib::clone!(
                #[weak(rename_to = page)]
                self,
                move |_| page.start_apply(&id)
            ));
            row.add_suffix(&save);
            row.add_suffix(&reapply);
            imp.notices.append(&row);
        }
        if view.is_some_and(|view| view.offer_save) {
            let row = notice(&words(Fixed::NoneActive), "dialog-information-symbolic");
            let save = button(&show_words(Fixed::SaveAs), None);
            save.connect_clicked(glib::clone!(
                #[weak(rename_to = page)]
                self,
                move |_| page.ask_name(NameMode::SaveLive, "", "")
            ));
            row.add_suffix(&save);
            imp.notices.append(&row);
        }
        let imported = view.map_or_default(|view| view.imported_broad.as_slice());
        if let Some(content) = broad(imported, &words(Fixed::ImportedBroad), 5) {
            content.set_margin_top(12);
            content.set_margin_bottom(12);
            content.set_margin_start(12);
            content.set_margin_end(12);
            let row = gtk::ListBoxRow::builder()
                .activatable(false)
                .child(&content)
                .build();
            imp.notices.append(&row);
        }
        imp.notices.set_visible(imp.notices.first_child().is_some());
    }

    fn show_list(&self, view: Option<&PresetsView>) {
        let imp = self.imp();
        imp.list.remove_all();
        let rows = view.map_or_default(|view| view.rows.as_slice());
        if let Some(view) = view {
            for row in rows {
                imp.list.append(&self.preset_row(view, row));
            }
        }
        imp.list.set_visible(!rows.is_empty());
        imp.empty.set_visible(rows.is_empty());
    }

    /// A preset's row: its name and what it holds, Save and Apply, and the other actions in a menu.
    /// The row says how its preset stands (`ListRow`); this only lays it out.
    fn preset_row(&self, view: &PresetsView, row: &ListRow) -> adw::ActionRow {
        let damaged = row.damaged();
        let summary = text::plain(&Message::preset_row(row));
        let widget = adw::ActionRow::builder()
            .title(row.name.as_str())
            .subtitle(summary.as_str())
            .use_markup(false)
            .activatable(!damaged)
            .build();
        let icon = gtk::Image::from_icon_name(row_icon(row.warns(), row.active));
        icon.set_accessible_role(gtk::AccessibleRole::Presentation);
        widget.add_prefix(&icon);
        if row.not_reviewed {
            widget.set_tooltip_text(Some(&words(Fixed::NotReviewedHint)));
        }
        let accessible = if damaged {
            page_words(Presets::UnusableFile {
                path: row.name.clone(),
            })
        } else {
            page_words(Presets::PresetAccessible {
                preset: row.name.clone(),
                summary,
            })
        };
        widget
            .upcast_ref::<gtk::Widget>()
            .update_property(&[gtk::accessible::Property::Label(&accessible)]);
        if !damaged {
            let id = row.id.clone();
            widget.connect_activated(glib::clone!(
                #[weak(rename_to = page)]
                self,
                move |_| page.open_editor(&id, false)
            ));
            self.add_save_and_apply(view, row, &widget);
        }
        if !damaged || row.saved {
            widget.add_suffix(&self.row_menu(view, row, &widget));
        }
        widget
    }

    fn add_save_and_apply(&self, view: &PresetsView, row: &ListRow, widget: &adw::ActionRow) {
        if row.unsaved {
            let save = button(&show_words(Fixed::Save), Some(&words(Fixed::SaveHint)));
            save.set_sensitive(view.can_save);
            let (id, name) = (row.id.clone(), row.name.clone());
            save.connect_clicked(glib::clone!(
                #[weak(rename_to = page)]
                self,
                move |_| page.ask_save(&id, &name)
            ));
            widget.add_suffix(&save);
        }
        let hint = row
            .apply
            .hint
            .map(|hint| text::plain(&Message::apply_hint(hint)));
        let apply = button(
            &show_words(if row.active {
                Fixed::Reapply
            } else {
                Fixed::ApplyAsks
            }),
            hint.as_deref(),
        );
        apply.set_sensitive(row.apply.enabled);
        let id = row.id.clone();
        apply.connect_clicked(glib::clone!(
            #[weak(rename_to = page)]
            self,
            move |_| page.start_apply(&id)
        ));
        widget.add_suffix(&apply);
    }

    /// The menu of a preset's other actions, on an action group of its row.
    /// Which of them can be asked now is the session's (`PresetsView`, `ListRow`).
    fn row_menu(
        &self,
        view: &PresetsView,
        row: &ListRow,
        widget: &adw::ActionRow,
    ) -> gtk::MenuButton {
        let group = gio::SimpleActionGroup::new();
        let menu = gio::Menu::new();
        let damaged = row.damaged();
        let (id, name) = (row.id.clone(), row.name.clone());
        let add = |action: &str, fixed: Fixed, enabled: bool, run: fn(&Self, &str, &str)| {
            let entry = gio::SimpleAction::new(action, None);
            entry.set_enabled(enabled);
            let (id, name) = (id.clone(), name.clone());
            entry.connect_activate(glib::clone!(
                #[weak(rename_to = page)]
                self,
                move |_, _| run(&page, &id, &name)
            ));
            group.add_action(&entry);
            menu.append(Some(&show_words(fixed)), Some(&format!("row.{action}")));
        };
        if row.can_discard {
            add("discard", Fixed::DiscardChanges, true, Self::ask_discard);
        }
        if !damaged {
            add("rules", Fixed::EditRules, true, |page, id, _| {
                page.open_editor(id, false);
            });
            add("text", Fixed::EditAsText, true, |page, id, _| {
                page.open_editor(id, true);
            });
            add(
                "rename",
                Fixed::RenameAsks,
                view.can_rename,
                |page, id, name| {
                    page.ask_name(NameMode::Rename, id, name);
                },
            );
            add(
                "export",
                Fixed::ExportAsks,
                row.can_export,
                Self::ask_export,
            );
            add("duplicate", Fixed::DuplicateAsks, true, |page, id, name| {
                page.ask_name(NameMode::Duplicate, id, name);
            });
        }
        add(
            "delete",
            Fixed::DeleteAsks,
            view.can_delete,
            Self::ask_delete,
        );
        widget.insert_action_group("row", Some(&group));
        more_button(&menu)
    }

    fn window(&self) -> Option<Window> {
        self.root().and_downcast::<Window>()
    }

    /// Says what a change ended with, the way its answer says.
    fn said(&self, answer: &Answer) {
        if let (Some(window), Some(message)) = (self.window(), answer.message.as_ref()) {
            window.tell(&text::plain(message), answer.tone);
        }
    }

    /// A change of the library ended: the row of a preset just imported takes the focus, and what the change
    /// ended with is said. The presets as they are after it came with the session's view before this.
    fn done(&self, action: PresetAction, id: &str, answer: &Answer) {
        let imp = self.imp();
        if answer.is_done()
            && action == PresetAction::Import
            && let Some(row) = imp
                .view
                .borrow()
                .as_ref()
                .and_then(|view| view.presets.row_of(id))
                .and_then(|at| imp.list.row_at_index(i32::try_from(at).unwrap_or(i32::MAX)))
        {
            row.grab_focus();
        }
        self.said(answer);
    }

    /// Apply: what changes is read first; the session's question follows the review.
    #[expect(
        clippy::unused_self,
        reason = "the page's rows and the editor ask the page; the session it forwards to is the frontend's one"
    )]
    pub fn start_apply(&self, id: &str) {
        let id = id.to_owned();
        session::with(|session| session.review_preset(id));
    }

    /// A review ended: one that went through is kept for Apply's question, which follows; why one did not is said.
    /// Every review answers the user's Apply, so none is someone else's.
    fn reviewed(&self, id: &str, answer: &Answer, review: Option<&Review>) {
        match review {
            Some(review) if answer.is_done() => {
                self.imp()
                    .review
                    .replace(Some((id.to_owned(), review.clone())));
            }
            _ => self.said(answer),
        }
    }

    /// The session's question of Apply, after its review: what applying the preset does and the devices it would
    /// stop, under the question's title and text, and its button.
    pub fn ask_apply(&self, serial: u64, question: &Question) {
        let imp = self.imp();
        crate::question::close(&imp.apply);
        let page = self.downgrade();
        let open = crate::question::dialog(Asking::Apply, serial, question, move || {
            if let Some(page) = page.upgrade() {
                page.imp().apply.take();
            }
        });
        if let Some((_, review)) = imp.review.borrow().as_ref() {
            open.dialog
                .set_extra_child(Some(&scrolled(&apply_extra(review))));
        }
        open.dialog
            .set_response_enabled("confirm", self.can_apply());
        open.dialog.present(self.root().as_ref());
        imp.apply.replace(Some(open));
    }

    /// The session withdrew its question of Apply.
    pub fn withdraw_apply(&self) {
        crate::question::close(&self.imp().apply);
    }

    /// The session's question before an edit that would leave no keyboard or mouse: the editor that sent the edit
    /// asks it, over the dialog the edit was made in. With no editor open, or one that sent no edit, there is nowhere
    /// to ask, and the edit is dropped.
    pub fn ask_edit(&self, serial: u64, question: &Question) {
        let editor = self.imp().editor.borrow().clone();
        match editor {
            Some(editor) if editor.is_waiting() => editor.ask_lockout(serial, question),
            _ => session::with(|session| session.answer(Asking::Edit, serial, false)),
        }
    }

    /// The session withdrew its question before an edit.
    pub fn withdraw_edit(&self) {
        let editor = self.imp().editor.borrow().clone();
        if let Some(editor) = editor {
            editor.withdraw_lockout();
        }
    }

    /// An apply ended: what it tells is said. One refused for a lock-out tells nothing: the session reviews the
    /// preset again by itself, and the review that follows asks.
    fn applied(&self, answer: &Answer) {
        self.said(answer);
    }

    /// The name dialog: new, from the connected devices, rename, duplicate, or the rules `USBGuard` has saved as a
    /// preset. `id` and `name` are the preset renamed or duplicated.
    fn ask_name(&self, mode: NameMode, id: &str, name: &str) {
        let (title, act) = mode.words();
        let first = match mode {
            NameMode::New => String::new(),
            NameMode::Generate => words(Fixed::DefaultGenerated),
            NameMode::Rename => name.to_owned(),
            NameMode::Duplicate => page_words(Presets::CopyName {
                preset: name.to_owned(),
            }),
            NameMode::SaveLive => words(Fixed::DefaultCurrent),
        };
        let extra = gtk::Box::new(gtk::Orientation::Vertical, 12);
        if mode == NameMode::Generate {
            extra.append(&wrapped(&words(Fixed::GenerateExplained)));
        }
        let field = adw::EntryRow::builder()
            .title(words(Fixed::Name))
            .text(first.as_str())
            .activates_default(true)
            .build();
        field
            .upcast_ref::<gtk::Widget>()
            .update_property(&[gtk::accessible::Property::Label(&words(
                Fixed::NameAccessible,
            ))]);
        let fields = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .css_classes(["boxed-list"])
            .build();
        fields.append(&field);
        extra.append(&fields);
        let problem = wrapped("");
        problem.add_css_class("error");
        extra.append(&problem);
        let rules = (mode == NameMode::New).then(|| rules_field(&extra));
        let dialog = alert(&words(title), None, "save", &show_words(act), true);
        dialog.set_extra_child(Some(&extra));
        let except = (mode == NameMode::Rename).then(|| id.to_owned());
        let check = glib::clone!(
            #[weak(rename_to = page)]
            self,
            #[weak]
            dialog,
            #[weak]
            problem,
            move |name: &str| {
                let refused = page
                    .imp()
                    .view
                    .borrow()
                    .as_ref()
                    .map_or(Some(None), |view| {
                        view.presets
                            .name_problem(name, except.as_deref())
                            .map(Message::name_problem)
                    });
                dialog.set_response_enabled("save", refused.is_none());
                let said = refused
                    .flatten()
                    .map_or_default(|message| text::plain(&message));
                problem.set_visible(!said.is_empty());
                problem.set_label(&said);
            }
        );
        check(&first);
        field.connect_changed(move |field| check(&field.text()));
        let id = id.to_owned();
        dialog.connect_response(
            Some("save"),
            glib::clone!(
                #[weak]
                field,
                move |_, _| {
                    let rules = rules.as_ref().map_or_default(|view| {
                        let buffer = view.buffer();
                        buffer
                            .text(&buffer.start_iter(), &buffer.end_iter(), false)
                            .to_string()
                    });
                    named(mode, &id, field.text().trim().to_owned(), rules);
                }
            ),
        );
        dialog.present(self.root().as_ref());
        field.grab_focus();
    }

    fn ask_delete(&self, id: &str, name: &str) {
        let dialog = alert(
            &words(Fixed::DeleteTitle),
            Some(&page_words(Presets::DeleteText {
                preset: name.to_owned(),
            })),
            "delete",
            &show_words(Fixed::Delete),
            false,
        );
        let id = id.to_owned();
        dialog.connect_response(Some("delete"), move |_, _| {
            let id = id.clone();
            session::with(|session| session.remove_preset(id));
        });
        dialog.present(self.root().as_ref());
    }

    fn ask_discard(&self, id: &str, name: &str) {
        let dialog = alert(
            &words(Fixed::DiscardTitle),
            Some(&page_words(Presets::DiscardText {
                preset: name.to_owned(),
            })),
            "discard",
            &show_words(Fixed::Discard),
            false,
        );
        let id = id.to_owned();
        dialog.connect_response(Some("discard"), move |_, _| {
            let id = id.clone();
            session::with(|session| session.discard_preset(id));
        });
        dialog.present(self.root().as_ref());
    }

    /// Save: what changes in the saved copy first; Save then asks for the password.
    fn ask_save(&self, id: &str, name: &str) {
        let Some(review) = self
            .imp()
            .view
            .borrow()
            .as_ref()
            .and_then(|view| view.presets.save_review(id))
        else {
            return;
        };
        let dialog = alert(
            &page_words(Presets::SaveTitle {
                preset: name.to_owned(),
            }),
            Some(&words(if review.saved {
                Fixed::SaveChanged
            } else {
                Fixed::SaveNew
            })),
            "save",
            &show_words(Fixed::Save),
            true,
        );
        dialog.set_extra_child(Some(&scrolled(&changes(&review.diff))));
        dialog.set_response_enabled("save", self.can_save());
        let id = id.to_owned();
        dialog.connect_response(Some("save"), move |_, _| {
            let id = id.clone();
            session::with(|session| session.save_preset(id));
        });
        dialog.present(self.root().as_ref());
    }

    fn ask_save_all(&self) {
        let reviews = self
            .imp()
            .view
            .borrow()
            .as_ref()
            .map_or_default(|view| view.presets.save_all_review());
        let extra = gtk::Box::new(gtk::Orientation::Vertical, 6);
        for review in &reviews {
            let diff = &review.diff;
            extra.append(&wrapped(&page_words(if review.saved {
                Presets::SaveAllSaved {
                    preset: review.name.clone(),
                    added: count(diff.added.len()),
                    removed: count(diff.removed.len()),
                    moved: count(diff.moved.len()),
                }
            } else {
                Presets::SaveAllNew {
                    preset: review.name.clone(),
                    count: count(diff.added.len()),
                }
            })));
        }
        let dialog = alert(
            &words(Fixed::SaveAllTitle),
            Some(&page_words(Presets::SaveAllIntro {
                count: count(reviews.len()),
            })),
            "save",
            &show_words(Fixed::SaveAll),
            true,
        );
        dialog.set_extra_child(Some(&scrolled(&extra)));
        dialog.set_response_enabled("save", self.can_save());
        dialog.connect_response(Some("save"), |_, _| {
            session::with(Session::save_all_presets);
        });
        dialog.present(self.root().as_ref());
    }

    /// Import: a rule file chosen in the file dialog (the portal in the Flatpak) becomes a preset, never applied.
    fn ask_import(&self) {
        let rules = gtk::FileFilter::new();
        rules.set_name(Some(&words(Fixed::RuleFiles)));
        rules.add_pattern("*.conf");
        rules.add_pattern("*.rules");
        let all = gtk::FileFilter::new();
        all.set_name(Some(&words(Fixed::AllFiles)));
        all.add_pattern("*");
        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&rules);
        filters.append(&all);
        let dialog = gtk::FileDialog::builder()
            .title(words(Fixed::ImportTitle))
            .modal(true)
            .filters(&filters)
            .default_filter(&rules)
            .build();
        dialog.open(
            self.window().as_ref(),
            None::<&gio::Cancellable>,
            |chosen| {
                if let Some(path) = chosen.ok().and_then(|file| file.path()) {
                    session::with(|session| session.import_preset(path));
                }
            },
        );
    }

    /// Export: the file dialog proposes a file named after the preset.
    fn ask_export(&self, id: &str, name: &str) {
        let conf = gtk::FileFilter::new();
        conf.set_name(Some(&words(Fixed::ConfFiles)));
        conf.add_pattern("*.conf");
        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&conf);
        let dialog = gtk::FileDialog::builder()
            .title(page_words(Presets::ExportTitle {
                preset: name.to_owned(),
            }))
            .modal(true)
            .initial_name(export_file_name(name))
            .filters(&filters)
            .default_filter(&conf)
            .build();
        let id = id.to_owned();
        dialog.save(
            self.window().as_ref(),
            None::<&gio::Cancellable>,
            move |chosen| {
                if let Some(path) = chosen.ok().and_then(|file| file.path()) {
                    session::with(|session| session.export_preset(id, path));
                }
            },
        );
    }

    /// Opens the editor of the preset `id`: its rules, or its text with `as_text`.
    pub fn open_editor(&self, id: &str, as_text: bool) {
        let imp = self.imp();
        let open = imp.editor.borrow().clone();
        let editor = match open {
            Some(editor) if editor.id() == id => editor,
            other => {
                if let Some(other) = other {
                    other.close();
                }
                let editor = Editor::new(self, id);
                imp.editor.replace(Some(editor.clone()));
                editor
            }
        };
        // the session reads the preset files again, since one may have changed outside the app
        session::with(Session::preset_editor_opened);
        if as_text {
            editor.show_text();
        } else {
            editor.show_rules();
        }
    }

    /// The editor closed: the page lets it go.
    pub fn editor_closed(&self, id: &str) {
        let imp = self.imp();
        let ours = imp
            .editor
            .borrow()
            .as_ref()
            .is_some_and(|editor| editor.id() == id);
        if ours {
            imp.editor.replace(None);
        }
    }
}

/// A notice of the active preset in the list above the presets: its words and an icon, the actions as suffixes.
fn notice(words: &str, icon: &str) -> adw::ActionRow {
    let row = adw::ActionRow::builder()
        .title(words)
        .use_markup(false)
        .title_lines(0)
        .build();
    let image = gtk::Image::from_icon_name(icon);
    image.set_accessible_role(gtk::AccessibleRole::Presentation);
    row.add_prefix(&image);
    row
}

/// The field for a new preset's rules, under its explanation, in `extra`.
fn rules_field(extra: &gtk::Box) -> gtk::TextView {
    extra.append(&wrapped(&words(Fixed::RulesExplained)));
    let view = gtk::TextView::builder()
        .monospace(true)
        .wrap_mode(gtk::WrapMode::None)
        .top_margin(6)
        .bottom_margin(6)
        .left_margin(6)
        .right_margin(6)
        .build();
    view.update_property(&[gtk::accessible::Property::Label(&words(
        Fixed::RulesAccessible,
    ))]);
    let frame = gtk::ScrolledWindow::builder()
        .min_content_height(160)
        .child(&view)
        .build();
    frame.add_css_class("card");
    extra.append(&frame);
    view
}

/// Hands what the name dialog asked for to the session.
fn named(mode: NameMode, id: &str, name: String, rules: String) {
    let id = id.to_owned();
    session::with(|session| match mode {
        NameMode::New => session.create_preset(name, rules),
        NameMode::Generate => session.generate_preset(name),
        NameMode::Rename => session.rename_preset(id, name),
        NameMode::Duplicate => session.duplicate_preset(id, name),
        NameMode::SaveLive => session.save_live_as(name),
    });
}

#[cfg(test)]
impl PresetsPage {
    /// The rows' titles and subtitles, in order; which banners show (busy, store problem, directory problem);
    /// whether the notice that the presets are not protected shows, how many notices there are, and whether the
    /// empty page shows.
    pub fn state(&self) -> (Vec<(String, String)>, [bool; 3], bool, usize, bool) {
        let imp = self.imp();
        let mut rows = Vec::new();
        let mut child = imp.list.first_child();
        while let Some(widget) = child {
            if let Some(row) = widget.downcast_ref::<adw::ActionRow>() {
                rows.push((
                    row.title().to_string(),
                    row.subtitle().map_or_default(|s| s.to_string()),
                ));
            }
            child = widget.next_sibling();
        }
        let mut notices = 0;
        let mut child = imp.notices.first_child();
        while let Some(widget) = child {
            notices += 1;
            child = widget.next_sibling();
        }
        (
            rows,
            [
                imp.busy.is_revealed(),
                imp.store_problem.is_revealed(),
                imp.problem.is_revealed(),
            ],
            imp.unprotected.is_visible(),
            notices,
            imp.empty.is_visible(),
        )
    }

    /// Whether Apply of the preset `id` takes a click now.
    pub fn apply_enabled(&self, id: &str) -> bool {
        self.view()
            .is_some_and(|view| view.row(id).is_some_and(|row| row.apply.enabled))
    }

    /// The open editor, if any.
    pub fn editor(&self) -> Option<std::rc::Rc<Editor>> {
        self.imp().editor.borrow().clone()
    }
}
