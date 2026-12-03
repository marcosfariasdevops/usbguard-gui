//! The pages that explain a state of the connection (`ui/guide_page.blp`): an icon, a heading, a few lines, then what
//! the user can do about it (commands to copy, `ui/command_box.blp`), with Retry always at hand. The app never runs a
//! command (ADR 0004).

use adw::prelude::*;
use adw::subclass::prelude::*;
use gtk::{gdk, glib};
use usbguard_gui_core::first_run::commands;
use usbguard_gui_core::text::pages::{app, guide};
use usbguard_gui_session::Guide;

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

/// One piece of a guide page below its explanation.
enum Piece {
    /// A command to copy, with what it is for, if it says.
    Command(Option<guide::Fixed>, &'static str),
    /// A line of text.
    Line(guide::Fixed),
}

/// What a guide page says: the window's title, the icon, the heading, the explanation and the pieces.
struct Content {
    title: guide::Fixed,
    icon: &'static str,
    heading: guide::Fixed,
    explanation: guide::Fixed,
    pieces: Vec<Piece>,
}

/// The page for `guide`; `None` for a state that has no guide page of this kind.
fn content(guide: Guide) -> Option<Content> {
    use guide::Fixed as G;
    let install = |key| commands::by_key(key).unwrap_or_default();
    Some(match guide {
        Guide::NotInstalled => Content {
            title: G::InstallTitle,
            icon: "system-software-install-symbolic",
            heading: G::NotInstalled,
            explanation: G::NotInstalledText,
            pieces: vec![
                Piece::Command(Some(G::Fedora), install("install-fedora")),
                Piece::Command(Some(G::DebianUbuntu), install("install-debian")),
                Piece::Command(Some(G::Arch), install("install-arch")),
            ],
        },
        Guide::NotRunning => Content {
            title: G::StartTitle,
            icon: "system-run-symbolic",
            heading: G::NotRunning,
            explanation: G::NotRunningText,
            pieces: vec![
                Piece::Command(Some(G::CreateThenStart), commands::SETUP),
                Piece::Line(G::WhenDone),
                Piece::Command(None, commands::DIAGNOSE),
            ],
        },
        Guide::Incompatible => Content {
            title: G::UpdateTitle,
            icon: "dialog-warning-symbolic",
            heading: G::Incompatible,
            explanation: G::IncompatibleText,
            pieces: vec![Piece::Command(Some(G::ShowVersion), commands::VERSION)],
        },
        Guide::ReadsDenied => Content {
            title: G::AllowReadingTitle,
            icon: "dialog-warning-symbolic",
            heading: G::ReadsDenied,
            explanation: G::ReadsDeniedText,
            pieces: vec![Piece::Command(Some(G::AllowReading), commands::ALLOW_READS)],
        },
        Guide::None | Guide::Checking | Guide::Interrupted | Guide::Generate => return None,
    })
}

impl GuidePage {
    /// Shows the page for `guide` and answers the window's title for it; `None`, and the page unchanged, for a state
    /// that has no guide page of this kind.
    pub fn show(&self, guide: Guide) -> Option<String> {
        let content = content(guide)?;
        let imp = self.imp();
        imp.status.set_icon_name(Some(content.icon));
        imp.status.set_title(&text::guide(content.heading));
        imp.status
            .set_description(Some(&glib::markup_escape_text(&text::guide(
                content.explanation,
            ))));
        imp.retry.set_label(&text::app(app::Fixed::Retry));
        while let Some(child) = imp.commands.first_child() {
            imp.commands.remove(&child);
        }
        for piece in content.pieces {
            match piece {
                Piece::Command(label, command) => imp
                    .commands
                    .append(&CommandBox::new(label.map(text::guide), command)),
                Piece::Line(line) => {
                    let label = gtk::Label::builder()
                        .label(text::guide(line))
                        .wrap(true)
                        .xalign(0.0)
                        .build();
                    imp.commands.append(&label);
                }
            }
        }
        Some(text::guide(content.title))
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
