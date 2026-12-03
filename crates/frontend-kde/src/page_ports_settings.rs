//! The Ports and Settings pages: their messages made from values
//! (`usbguard_gui_core::text::pages::ports_settings::Page`), one typed call each.

#![expect(
    clippy::unnecessary_box_returns,
    reason = "cxx-qt makes a boxed constructor for every object, and this one has no state to make it bigger"
)]

use cxx_qt_lib::QString;
use usbguard_gui_core::text::pages::{Page, ports_settings::Page as Group};

use crate::text::{count, say_page as say};

#[cxx_qt::bridge]
mod ffi {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        /// The Ports and Settings pages: their words made from values.
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        type PortsSettingsText = super::PortsSettingsTextRust;

        /// A port template was written into the active preset, `preset` its name.
        #[qinvokable]
        fn template_written(self: &PortsSettingsText, preset: &QString) -> QString;

        /// A port template was not written, `reason` why in words.
        #[qinvokable]
        fn template_not_written(self: &PortsSettingsText, reason: &QString) -> QString;

        /// What is in a port: the `first` device's name and how many more (`count`).
        #[qinvokable]
        fn contents(self: &PortsSettingsText, first: &QString, count: i32) -> QString;

        /// A port the user did not name, by the kernel's `names` for it.
        #[qinvokable]
        fn port_named(self: &PortsSettingsText, names: &QString) -> QString;

        /// A duplicated layout starts with the corrections of the `layout` it copies.
        #[qinvokable]
        fn duplicate_layout_hint(self: &PortsSettingsText, layout: &QString) -> QString;

        /// A port template that allows `count` listed devices.
        #[qinvokable]
        fn template_devices(self: &PortsSettingsText, count: i32) -> QString;

        /// A port template that allows one `kind` of device.
        #[qinvokable]
        fn template_kind(self: &PortsSettingsText, kind: &QString) -> QString;

        /// A port's accessible name: its `name`, what is in it and its `state`.
        #[qinvokable]
        fn port_accessible(
            self: &PortsSettingsText,
            name: &QString,
            contents: &QString,
            state: &QString,
        ) -> QString;

        /// A port on the outline that the user named: its `name` and what is in it.
        #[qinvokable]
        fn port_button(self: &PortsSettingsText, name: &QString, contents: &QString) -> QString;

        /// A port's tooltip: its `name` and its `state`.
        #[qinvokable]
        fn port_tooltip(self: &PortsSettingsText, name: &QString, state: &QString) -> QString;

        /// The ports' corrections could not be saved, `detail` the system's error message.
        #[qinvokable]
        fn ports_not_saved(self: &PortsSettingsText, detail: &QString) -> QString;

        /// How many ports (`count`) are hidden from the outline.
        #[qinvokable]
        fn hidden_ports(self: &PortsSettingsText, count: i32) -> QString;

        /// A USB controller in the tree, by where it is in the computer.
        #[qinvokable]
        fn controller(self: &PortsSettingsText, place: &QString) -> QString;

        /// The question before deleting the `layout`.
        #[qinvokable]
        fn delete_layout(self: &PortsSettingsText, layout: &QString) -> QString;

        /// A device to tick: its name and the `port` it is in.
        #[qinvokable]
        fn device_choice(self: &PortsSettingsText, device: &QString, port: &QString) -> QString;

        /// The side the firmware gives a port, as the first choice of the side list.
        #[qinvokable]
        fn firmware_side(self: &PortsSettingsText, side: &QString) -> QString;

        /// Where a port template goes: first in the `preset`.
        #[qinvokable]
        fn written_first(self: &PortsSettingsText, preset: &QString) -> QString;

        /// A device's accessible name: its `name` and its `state`.
        #[qinvokable]
        fn device_accessible(self: &PortsSettingsText, name: &QString, state: &QString) -> QString;

        /// A rule that names the port: what it does and the device or its text.
        #[qinvokable]
        fn rule_line(self: &PortsSettingsText, target: &QString, rule: &QString) -> QString;

        /// The only keyboard or mouse that work, `names` one per line.
        #[qinvokable]
        fn lock_out(self: &PortsSettingsText, names: &QString) -> QString;
    }
}

#[derive(Default)]
pub struct PortsSettingsTextRust;

fn page(page: Group) -> QString {
    say(Page::PortsSettings(page))
}

#[expect(
    clippy::unused_self,
    reason = "a Qt invokable has to take self; the words are core's and need no state"
)]
impl ffi::PortsSettingsText {
    fn template_written(&self, preset: &QString) -> QString {
        page(Group::TemplateWritten {
            preset: preset.to_string(),
        })
    }

    fn template_not_written(&self, reason: &QString) -> QString {
        page(Group::TemplateNotWritten {
            reason: reason.to_string(),
        })
    }

    fn contents(&self, first: &QString, n: i32) -> QString {
        page(Group::Contents {
            first: first.to_string(),
            count: count(n),
        })
    }

    fn port_named(&self, names: &QString) -> QString {
        page(Group::PortNamed {
            names: names.to_string(),
        })
    }

    fn duplicate_layout_hint(&self, layout: &QString) -> QString {
        page(Group::DuplicateLayoutHint {
            layout: layout.to_string(),
        })
    }

    fn template_devices(&self, n: i32) -> QString {
        page(Group::TemplateDevices { count: count(n) })
    }

    fn template_kind(&self, kind: &QString) -> QString {
        page(Group::TemplateKind {
            kind: kind.to_string(),
        })
    }

    fn port_accessible(&self, name: &QString, contents: &QString, state: &QString) -> QString {
        page(Group::PortAccessible {
            name: name.to_string(),
            contents: contents.to_string(),
            state: state.to_string(),
        })
    }

    fn port_button(&self, name: &QString, contents: &QString) -> QString {
        page(Group::PortButton {
            name: name.to_string(),
            contents: contents.to_string(),
        })
    }

    fn port_tooltip(&self, name: &QString, state: &QString) -> QString {
        page(Group::PortTooltip {
            name: name.to_string(),
            state: state.to_string(),
        })
    }

    fn ports_not_saved(&self, detail: &QString) -> QString {
        page(Group::PortsNotSaved {
            detail: detail.to_string(),
        })
    }

    fn hidden_ports(&self, n: i32) -> QString {
        page(Group::HiddenPorts { count: count(n) })
    }

    fn controller(&self, place: &QString) -> QString {
        page(Group::Controller {
            place: place.to_string(),
        })
    }

    fn delete_layout(&self, layout: &QString) -> QString {
        page(Group::DeleteLayout {
            layout: layout.to_string(),
        })
    }

    fn device_choice(&self, device: &QString, port: &QString) -> QString {
        page(Group::DeviceChoice {
            device: device.to_string(),
            port: port.to_string(),
        })
    }

    fn firmware_side(&self, side: &QString) -> QString {
        page(Group::FirmwareSide {
            side: side.to_string(),
        })
    }

    fn written_first(&self, preset: &QString) -> QString {
        page(Group::WrittenFirst {
            preset: preset.to_string(),
        })
    }

    fn device_accessible(&self, name: &QString, state: &QString) -> QString {
        page(Group::DeviceAccessible {
            name: name.to_string(),
            state: state.to_string(),
        })
    }

    fn rule_line(&self, target: &QString, rule: &QString) -> QString {
        page(Group::RuleLine {
            target: target.to_string(),
            rule: rule.to_string(),
        })
    }

    fn lock_out(&self, names: &QString) -> QString {
        page(Group::LockOut {
            names: names.to_string(),
        })
    }
}
