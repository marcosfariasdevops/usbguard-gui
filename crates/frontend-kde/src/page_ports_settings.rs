//! The Ports and Settings pages: their messages made from values
//! (`usbguard_gui_core::text::pages::ports_settings::Page`), one typed call each.

#![expect(
    clippy::unnecessary_box_returns,
    reason = "cxx-qt makes a boxed constructor for every object, and this one has no state to make it bigger"
)]

use cxx_qt_lib::QString;
use usbguard_gui_core::text::pages::{Page, ports_settings::Page as Group};
use usbguard_gui_core::text::port_text;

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

        /// A duplicated layout starts with the corrections of the `layout` it copies.
        #[qinvokable]
        fn duplicate_layout_hint(self: &PortsSettingsText, layout: &QString) -> QString;

        /// The ports' corrections could not be saved, `detail` the system's error message.
        #[qinvokable]
        fn ports_not_saved(self: &PortsSettingsText, detail: &QString) -> QString;

        /// How many ports (`count`) are hidden from the outline.
        #[qinvokable]
        fn hidden_ports(self: &PortsSettingsText, count: i32) -> QString;

        /// The question before deleting the `layout`.
        #[qinvokable]
        fn delete_layout(self: &PortsSettingsText, layout: &QString) -> QString;

        /// A device to tick: its `device` name (the word for none when empty) and the `port` it is in.
        #[qinvokable]
        fn device_choice(self: &PortsSettingsText, device: &QString, port: &QString) -> QString;

        /// The side the firmware gives a port, as the first choice of the side list.
        #[qinvokable]
        fn firmware_side(self: &PortsSettingsText, side: &QString) -> QString;

        /// Where a port template goes: first in the `preset`.
        #[qinvokable]
        fn written_first(self: &PortsSettingsText, preset: &QString) -> QString;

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

    fn duplicate_layout_hint(&self, layout: &QString) -> QString {
        page(Group::DuplicateLayoutHint {
            layout: layout.to_string(),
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

    fn delete_layout(&self, layout: &QString) -> QString {
        page(Group::DeleteLayout {
            layout: layout.to_string(),
        })
    }

    fn device_choice(&self, device: &QString, port: &QString) -> QString {
        page(Group::DeviceChoice {
            device: port_text::device_name(&device.to_string()),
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
