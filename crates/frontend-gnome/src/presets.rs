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
use usbguard_gui_core::active::{Review, Status};
use usbguard_gui_core::presets::{ApplyFacts, Error, ListRow, export_file_name};
use usbguard_gui_core::protection::Protection;
use usbguard_gui_core::rule::BroadRule;
use usbguard_gui_core::text::Message;
use usbguard_gui_core::text::pages::app;
use usbguard_gui_core::text::pages::presets::{Fixed, Page as Presets, PresetFacts};
use usbguard_gui_session::{
    ActiveView, Answer, PresetAction, PresetsEvent, PresetsView, Session, StoreState,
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
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    use adw::subclass::prelude::*;
    use gtk::glib;
    use usbguard_gui_core::protection::Protection;
    use usbguard_gui_core::rule::BroadRule;
    use usbguard_gui_session::{ActiveView, PresetsView};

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
        /// The presets as the session sent them last.
        pub view: RefCell<Option<PresetsView>>,
        /// The active preset as the session sent it last.
        pub active: RefCell<Option<ActiveView>>,
        pub connected: Cell<bool>,
        /// The protection state, `None` while it is not known.
        pub protection: Cell<Option<Protection>>,
        /// The preset a review or an apply is for, and its name.
        pub applying: RefCell<Option<(String, String)>>,
        /// The broad rules of the preset just imported, shown until the next action.
        pub imported: RefCell<Vec<BroadRule>>,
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

/// What every row of the list is shown against.
struct Shown {
    facts: ApplyFacts,
    store_known: bool,
    waiting: bool,
    unreviewed: Vec<String>,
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

    /// The daemon is reached, or no longer is.
    pub fn set_connected(&self, connected: bool) {
        self.imp().connected.set(connected);
        self.show();
    }

    /// The protection state, `None` while it is not known: Apply waits while it is Paused.
    pub fn set_protection(&self, protection: Option<Protection>) {
        self.imp().protection.set(protection);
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
            PresetsEvent::Active(view) => {
                imp.active.replace(Some(view.clone()));
                self.show();
            }
            PresetsEvent::Done { action, id, answer } => self.done(*action, id, answer),
            PresetsEvent::Reviewed { id, answer, review } => {
                self.reviewed(id, answer, review.as_deref());
            }
            PresetsEvent::Applied { id, answer, .. } => self.applied(id, answer),
            PresetsEvent::ActiveSaved { answer, .. } => self.said(answer),
            PresetsEvent::Edited {
                tag,
                action,
                answer,
                names,
                ..
            } => {
                let editor = imp.editor.borrow().clone();
                if let Some(editor) = editor {
                    editor.edited(*tag, action, answer, names);
                }
            }
        }
    }

    /// The presets as the session sent them last.
    pub fn view(&self) -> Option<PresetsView> {
        self.imp().view.borrow().clone()
    }

    /// The active preset as the session sent it last.
    pub fn active(&self) -> Option<ActiveView> {
        self.imp().active.borrow().clone()
    }

    /// Whether the daemon is reached.
    pub fn connected(&self) -> bool {
        self.imp().connected.get()
    }

    /// What the window knows that decides whether a preset can be applied.
    pub fn facts(&self) -> ApplyFacts {
        let imp = self.imp();
        let active = imp.active.borrow();
        ApplyFacts {
            connected: imp.connected.get(),
            protection: imp.protection.get(),
            busy: active.as_ref().is_some_and(|active| active.busy),
            active_id: active
                .as_ref()
                .and_then(|active| active.id.clone())
                .unwrap_or_default(),
            active_status: active.as_ref().map_or(Status::None, |active| active.status),
        }
    }

    fn store_known(&self) -> bool {
        self.imp()
            .view
            .borrow()
            .as_ref()
            .is_some_and(|view| view.store == StoreState::Known)
    }

    fn waiting(&self) -> bool {
        self.imp()
            .view
            .borrow()
            .as_ref()
            .is_some_and(|view| view.waiting)
    }

    /// Shows the presets, the notices and the editor as they are now.
    fn show(&self) {
        let imp = self.imp();
        let view = imp.view.borrow().clone();
        let active = imp.active.borrow().clone();
        self.show_banners(view.as_ref(), active.as_ref());
        let generating = view.as_ref().is_some_and(|view| view.generating);
        imp.from_devices
            .set_sensitive(imp.connected.get() && !generating);
        let unsaved = view.as_ref().map_or(0, |view| view.presets.unsaved_count());
        imp.save_all.set_visible(unsaved > 0);
        imp.save_all
            .set_sensitive(!self.waiting() && self.store_known());
        let listed = view.as_ref().map_or(0, |view| view.presets.presets().len());
        imp.unprotected.set_visible(
            view.as_ref()
                .is_some_and(|view| !view.presets.has_store() && listed > 0),
        );
        self.show_notices(active.as_ref(), listed);
        self.show_list(view.as_ref());
        let editor = imp.editor.borrow().clone();
        if let Some(editor) = editor {
            editor.refresh();
        }
    }

    fn show_banners(&self, view: Option<&PresetsView>, active: Option<&ActiveView>) {
        let imp = self.imp();
        let busy = if view.is_some_and(|view| view.generating) {
            Some(Fixed::ReadingDevices)
        } else if view.is_some_and(|view| view.waiting) || active.is_some_and(|active| active.busy)
        {
            Some(Fixed::Working)
        } else if view.is_some_and(|view| view.store == StoreState::Loading) {
            Some(Fixed::ReadingSaved)
        } else {
            None
        };
        imp.busy.set_title(&busy.map_or_default(words));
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
    fn show_notices(&self, active: Option<&ActiveView>, listed: usize) {
        let imp = self.imp();
        imp.notices.remove_all();
        if let Some(active) = active.filter(|active| active.status == Status::Modified) {
            let row = notice(
                &page_words(Presets::ActiveModified {
                    preset: active.name.clone(),
                }),
                "dialog-warning-symbolic",
            );
            let save = button(
                &show_words(Fixed::SaveInto),
                Some(&words(Fixed::SaveIntoHint)),
            );
            save.set_sensitive(!active.busy);
            save.connect_clicked(glib::clone!(
                #[weak(rename_to = page)]
                self,
                move |_| {
                    page.imp().imported.replace(Vec::new());
                    session::with(Session::save_into_preset);
                }
            ));
            let reapply = button(
                &show_words(Fixed::ReapplyPreset),
                Some(&words(Fixed::ReapplyHint)),
            );
            reapply.set_sensitive(self.facts().open());
            let (id, name) = (active.id.clone().unwrap_or_default(), active.name.clone());
            reapply.connect_clicked(glib::clone!(
                #[weak(rename_to = page)]
                self,
                move |_| page.ask_apply(&id, &name)
            ));
            row.add_suffix(&save);
            row.add_suffix(&reapply);
            imp.notices.append(&row);
        }
        if active.is_some_and(|active| active.offer_save) && listed > 0 {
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
        let imported = imp.imported.borrow().clone();
        if let Some(content) = broad(&imported, &words(Fixed::ImportedBroad), 5) {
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
        let rows = view.map_or_default(|view| view.presets.list());
        let shown = Shown {
            facts: self.facts(),
            store_known: self.store_known(),
            waiting: self.waiting(),
            unreviewed: self
                .imp()
                .active
                .borrow()
                .as_ref()
                .map_or_default(|active| active.unreviewed.clone()),
        };
        if let Some(view) = view {
            for row in &rows {
                imp.list.append(&self.preset_row(view, row, &shown));
            }
        }
        imp.list.set_visible(!rows.is_empty());
        imp.empty.set_visible(rows.is_empty());
    }

    /// A preset's row: its name and what it holds, Save and Apply, and the other actions in a menu.
    fn preset_row(&self, view: &PresetsView, row: &ListRow, shown: &Shown) -> adw::ActionRow {
        let damaged = row.damaged();
        let is_active =
            !damaged && !shown.facts.active_id.is_empty() && row.id == shown.facts.active_id;
        let not_reviewed = !damaged && shown.unreviewed.contains(&row.id);
        let summary = row.damage.as_ref().map_or_else(
            || {
                page_words(Presets::Summary(PresetFacts {
                    active: is_active,
                    modified: is_active && shown.facts.active_status == Status::Modified,
                    unsaved: row.unsaved,
                    saved: row.saved,
                    not_reviewed,
                    rules: count(row.rule_count),
                    broad: count(row.broad_count),
                    disabled: count(row.disabled_count),
                    unreadable: count(row.unreadable_lines),
                }))
            },
            |problem| text::plain(&Message::damaged_preset(problem, row.saved)),
        );
        let widget = adw::ActionRow::builder()
            .title(row.name.as_str())
            .subtitle(summary.as_str())
            .use_markup(false)
            .activatable(!damaged)
            .build();
        let icon = gtk::Image::from_icon_name(row_icon(
            damaged || (not_reviewed && row.broad_count > 0),
            is_active,
        ));
        icon.set_accessible_role(gtk::AccessibleRole::Presentation);
        widget.add_prefix(&icon);
        if not_reviewed {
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
            self.add_save_and_apply(view, row, is_active, shown, &widget);
        }
        if !damaged || row.saved {
            widget.add_suffix(&self.row_menu(row, shown, &widget));
        }
        widget
    }

    fn add_save_and_apply(
        &self,
        view: &PresetsView,
        row: &ListRow,
        is_active: bool,
        shown: &Shown,
        widget: &adw::ActionRow,
    ) {
        if row.unsaved {
            let save = button(&show_words(Fixed::Save), Some(&words(Fixed::SaveHint)));
            save.set_sensitive(!shown.waiting && shown.store_known);
            let (id, name) = (row.id.clone(), row.name.clone());
            save.connect_clicked(glib::clone!(
                #[weak(rename_to = page)]
                self,
                move |_| page.ask_save(&id, &name)
            ));
            widget.add_suffix(&save);
        }
        let offer = shown.facts.offer(&view.presets, &row.id, shown.store_known);
        let hint = offer
            .hint
            .map(|hint| text::plain(&Message::apply_hint(hint)));
        let apply = button(
            &show_words(if is_active {
                Fixed::Reapply
            } else {
                Fixed::ApplyAsks
            }),
            hint.as_deref(),
        );
        apply.set_sensitive(offer.enabled);
        let (id, name) = (row.id.clone(), row.name.clone());
        apply.connect_clicked(glib::clone!(
            #[weak(rename_to = page)]
            self,
            move |_| page.ask_apply(&id, &name)
        ));
        widget.add_suffix(&apply);
    }

    /// The menu of a preset's other actions, on an action group of its row.
    fn row_menu(&self, row: &ListRow, shown: &Shown, widget: &adw::ActionRow) -> gtk::MenuButton {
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
        if row.unsaved && row.saved && !damaged {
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
                !shown.waiting,
                |page, id, name| {
                    page.ask_name(NameMode::Rename, id, name);
                },
            );
            add(
                "export",
                Fixed::ExportAsks,
                row.unreadable_lines == 0,
                Self::ask_export,
            );
            add("duplicate", Fixed::DuplicateAsks, true, |page, id, name| {
                page.ask_name(NameMode::Duplicate, id, name);
            });
        }
        add(
            "delete",
            Fixed::DeleteAsks,
            !shown.waiting,
            Self::ask_delete,
        );
        widget.insert_action_group("row", Some(&group));
        more_button(&menu)
    }

    fn window(&self) -> Option<Window> {
        self.root().and_downcast::<Window>()
    }

    /// Says what a change ended with: a warning the user can put right, or an error.
    fn said(&self, answer: &Answer) {
        let (Some(window), Some(message)) = (self.window(), answer.message.as_ref()) else {
            return;
        };
        let words = text::plain(message);
        if answer.key.is_empty() || Error::key_warns(answer.key) {
            window.toast(&words);
        } else {
            window.alert(&words);
        }
    }

    /// A change of the library ended.
    fn done(&self, action: PresetAction, id: &str, answer: &Answer) {
        let imp = self.imp();
        imp.imported.replace(Vec::new());
        if answer.key.is_empty() && action == PresetAction::Import {
            let broad: Vec<BroadRule> = imp.view.borrow().as_ref().map_or_default(|view| {
                view.presets
                    .get(id)
                    .map_or_default(usbguard_gui_core::presets::Preset::broad_rules)
            });
            imp.imported.replace(broad);
            if let Some(row) = imp
                .view
                .borrow()
                .as_ref()
                .and_then(|view| view.presets.row_of(id))
                .and_then(|at| imp.list.row_at_index(i32::try_from(at).unwrap_or(i32::MAX)))
            {
                row.grab_focus();
            }
        }
        self.show();
        self.said(answer);
    }

    /// Apply: what changes is read first, and the review follows the answer.
    pub fn ask_apply(&self, id: &str, name: &str) {
        let imp = self.imp();
        imp.imported.replace(Vec::new());
        imp.applying.replace(Some((id.to_owned(), name.to_owned())));
        let id = id.to_owned();
        session::with(|session| session.review_preset(id));
    }

    fn reviewed(&self, id: &str, answer: &Answer, review: Option<&Review>) {
        let Some((applying, name)) = self.imp().applying.borrow().clone() else {
            return;
        };
        if applying != id {
            return;
        }
        match review {
            Some(review) if answer.key == "ok" => self.present_apply(id, &name, review),
            _ => self.said(answer),
        }
    }

    /// The Apply review: what applying the preset does, the devices it would stop, and Apply.
    fn present_apply(&self, id: &str, name: &str, review: &Review) {
        let locked_out = review
            .lockout
            .as_ref()
            .is_some_and(|names| !names.is_empty());
        let dialog = alert(
            &page_words(Presets::ApplyTitle {
                preset: name.to_owned(),
            }),
            Some(&page_words(Presets::ApplyIntro {
                prompts: count(review.prompts),
            })),
            "apply",
            &show_words(if locked_out {
                Fixed::ApplyAnyway
            } else {
                Fixed::Apply
            }),
            !locked_out,
        );
        dialog.set_extra_child(Some(&scrolled(&apply_extra(review))));
        dialog.set_response_enabled("apply", self.facts().open());
        let id = id.to_owned();
        dialog.connect_response(Some("apply"), move |_, _| {
            let id = id.clone();
            session::with(|session| session.apply_preset(id, locked_out));
        });
        dialog.present(self.root().as_ref());
    }

    fn applied(&self, id: &str, answer: &Answer) {
        if answer.key == "lockout" {
            let id = id.to_owned();
            session::with(|session| session.review_preset(id));
            return;
        }
        let (Some(window), Some(message)) = (self.window(), answer.message.as_ref()) else {
            return;
        };
        if answer.key == "done" {
            window.toast(&text::plain(message));
        } else {
            window.alert(&text::plain(message));
        }
    }

    /// The name dialog: new, from the connected devices, rename, duplicate, or the rules `USBGuard` has saved as a
    /// preset. `id` and `name` are the preset renamed or duplicated.
    fn ask_name(&self, mode: NameMode, id: &str, name: &str) {
        self.imp().imported.replace(Vec::new());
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
        self.imp().imported.replace(Vec::new());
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
        self.imp().imported.replace(Vec::new());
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
        self.imp().imported.replace(Vec::new());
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
        dialog.set_response_enabled("save", !self.waiting() && self.store_known());
        let id = id.to_owned();
        dialog.connect_response(Some("save"), move |_, _| {
            let id = id.clone();
            session::with(|session| session.save_preset(id));
        });
        dialog.present(self.root().as_ref());
    }

    fn ask_save_all(&self) {
        self.imp().imported.replace(Vec::new());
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
        dialog.set_response_enabled("save", !self.waiting() && self.store_known());
        dialog.connect_response(Some("save"), |_, _| {
            session::with(Session::save_all_presets);
        });
        dialog.present(self.root().as_ref());
    }

    /// Import: a rule file chosen in the file dialog (the portal in the Flatpak) becomes a preset, never applied.
    fn ask_import(&self) {
        self.imp().imported.replace(Vec::new());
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
        self.imp().imported.replace(Vec::new());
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
        imp.imported.replace(Vec::new());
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
        // why: a preset file may have changed outside the app since it was read
        session::with(Session::reload_presets);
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
        self.view().is_some_and(|view| {
            self.facts()
                .offer(&view.presets, id, self.store_known())
                .enabled
        })
    }

    /// The open editor, if any.
    pub fn editor(&self) -> Option<std::rc::Rc<Editor>> {
        self.imp().editor.borrow().clone()
    }
}
