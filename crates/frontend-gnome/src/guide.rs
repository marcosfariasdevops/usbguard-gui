//! The pages that explain a state of the connection (`ui/guide_page.blp`): an icon, a heading, a few lines, then what
//! the user can do about it (commands to copy, `ui/command_box.blp`), with Retry always at hand. What each page says
//! and which commands and lines it shows are core's (`first_run::Explained::content`); this file lays them out. The
//! app never runs a command (ADR 0004).

use adw::prelude::*;
use adw::subclass::prelude::*;
use gtk::{gdk, glib};
use usbguard_gui_core::first_run::{Emblem, Explained, Piece};
use usbguard_gui_core::text::pages::app;

use crate::text;
use crate::window::Window;

mod imp {
    use adw::subclass::prelude::*;
    use gtk::glib;

    #[derive(Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/marcosfarias/UsbguardGui/Gnome/guide_page.ui")]
    pub struct GuidePage {
        #[template_child]
        pub status: TemplateChild<adw::StatusPage>,
        #[template_child]
        pub commands: TemplateChild<gtk::Box>,
        #[template_child]
        pub retry: TemplateChild<gtk::Button>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for GuidePage {
        const NAME: &'static str = "UsbguardGuiGuidePage";
        type Type = super::GuidePage;
        type ParentType = adw::Bin;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for GuidePage {}
    impl WidgetImpl for GuidePage {}
    impl BinImpl for GuidePage {}

    #[derive(Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/marcosfarias/UsbguardGui/Gnome/command_box.ui")]
    pub struct CommandBox {
        #[template_child]
        pub row: TemplateChild<adw::ActionRow>,
        #[template_child]
        pub copy: TemplateChild<gtk::Button>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for CommandBox {
        const NAME: &'static str = "UsbguardGuiCommandBox";
        type Type = super::CommandBox;
        type ParentType = adw::PreferencesGroup;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for CommandBox {}
    impl WidgetImpl for CommandBox {}
    impl PreferencesGroupImpl for CommandBox {}
}

glib::wrapper! {
    pub struct GuidePage(ObjectSubclass<imp::GuidePage>)
        @extends adw::Bin, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

glib::wrapper! {
    pub struct CommandBox(ObjectSubclass<imp::CommandBox>)
        @extends adw::PreferencesGroup, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

/// The name of the icon theme's icon for what a page's emblem stands for.
const fn icon(emblem: Emblem) -> &'static str {
    match emblem {
        Emblem::Install => "system-software-install-symbolic",
        Emblem::Start => "system-run-symbolic",
        Emblem::Warning => "dialog-warning-symbolic",
    }
}

impl GuidePage {
    /// Shows the page core has for `explained` and answers the window's title for it.
    pub fn show(&self, explained: Explained) -> String {
        let content = explained.content();
        let imp = self.imp();
        imp.status.set_icon_name(Some(icon(content.emblem)));
        imp.status.set_title(&text::plain(&content.heading));
        imp.status
            .set_description(Some(&glib::markup_escape_text(&text::plain(
                &content.explanation,
            ))));
        imp.retry.set_label(&text::app(app::Fixed::Retry));
        while let Some(child) = imp.commands.first_child() {
            imp.commands.remove(&child);
        }
        for piece in &content.pieces {
            match piece {
                Piece::Command { label, command } => imp
                    .commands
                    .append(&CommandBox::new(label.as_ref().map(text::plain), command)),
                Piece::Line(line) => {
                    let label = gtk::Label::builder()
                        .label(text::plain(line))
                        .wrap(true)
                        .xalign(0.0)
                        .build();
                    imp.commands.append(&label);
                }
            }
        }
        text::plain(&content.title)
    }
}

#[cfg(test)]
impl GuidePage {
    /// The heading, then each piece below the explanation: a command (true) with its text, or a line (false) with
    /// its words.
    pub fn state(&self) -> (String, Vec<(bool, String)>) {
        let imp = self.imp();
        let mut pieces = Vec::new();
        let mut child = imp.commands.first_child();
        while let Some(widget) = child {
            if let Some(command) = widget.downcast_ref::<CommandBox>() {
                pieces.push((true, command.imp().row.title().to_string()));
            } else if let Some(line) = widget.downcast_ref::<gtk::Label>() {
                pieces.push((false, line.label().to_string()));
            }
            child = widget.next_sibling();
        }
        (imp.status.title().to_string(), pieces)
    }
}

impl CommandBox {
    /// A command to copy, under what it is for when `label` says.
    #[must_use]
    pub fn new(label: Option<String>, command: &str) -> Self {
        let this: Self = glib::Object::new();
        let imp = this.imp();
        if let Some(label) = &label {
            this.set_title(&glib::markup_escape_text(label));
        }
        imp.row.set_title(command);
        imp.row
            .upcast_ref::<gtk::Widget>()
            .update_property(&[gtk::accessible::Property::Label(&label.map_or_else(
                || text::app(app::Fixed::Command),
                |label| {
                    text::page(usbguard_gui_core::text::pages::Page::App(
                        app::Page::Command { label },
                    ))
                },
            ))]);
        imp.copy
            .set_tooltip_text(Some(&text::app(app::Fixed::Copy)));
        imp.copy
            .update_property(&[gtk::accessible::Property::Label(&text::app(
                app::Fixed::CopyCommand,
            ))]);
        let command = command.to_owned();
        imp.copy.connect_clicked(move |button| {
            gdk::Display::default()
                .map(|display| display.clipboard())
                .inspect(|clipboard| clipboard.set_text(&command));
            if let Some(window) = button.root().and_downcast::<Window>() {
                window.toast(&text::app(app::Fixed::Copied));
            }
        });
        this
    }
}
