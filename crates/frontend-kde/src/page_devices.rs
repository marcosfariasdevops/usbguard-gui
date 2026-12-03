//! The Devices, Rules and Activity pages: their messages made from values
//! (`usbguard_gui_core::text::pages::devices::Page`), one typed call each.

#![expect(
    clippy::unnecessary_box_returns,
    reason = "cxx-qt makes a boxed constructor for every object, and this one has no state to make it bigger"
)]

use cxx_qt_lib::QString;
use usbguard_gui_core::text::pages::{
    Page,
    devices::{Device, Page as Devices},
};

use crate::text::{count, say_page as say};

#[cxx_qt::bridge]
mod ffi {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        /// The Devices, Rules and Activity pages: their words made from values.
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        type DevicesText = super::DevicesTextRust;

        /// A Block was cancelled: `device` is the device's name.
        #[qinvokable]
        fn not_blocked(self: &DevicesText, device: &QString) -> QString;

        /// Allow always for a device without a serial number: its rule allows any device of the model.
        #[qinvokable]
        fn always_any_of_model(self: &DevicesText, device: &QString) -> QString;

        /// Allow always only in the port `port`.
        #[qinvokable]
        fn always_only_port(self: &DevicesText, device: &QString, port: &QString) -> QString;

        /// Allow always in any port.
        #[qinvokable]
        fn always_any_port(self: &DevicesText, device: &QString) -> QString;

        /// The accessible name of a device in the list; `link` is empty when the daemon does not say how it is connected.
        #[qinvokable]
        fn device_accessible(
            self: &DevicesText,
            name: &QString,
            kind: &QString,
            link: &QString,
            port: &QString,
            state: &QString,
        ) -> QString;

        /// The vendor and product from the USB ID database with the USB ID.
        #[qinvokable]
        fn maker_and_id(self: &DevicesText, maker: &QString, id: &QString) -> QString;

        /// A device's kind, how it is connected (`link`, or empty) and its port, in one line.
        #[qinvokable]
        fn kind_link_port(
            self: &DevicesText,
            kind: &QString,
            link: &QString,
            port: &QString,
        ) -> QString;

        /// A port, by its name.
        #[qinvokable]
        fn port(self: &DevicesText, port: &QString) -> QString;

        /// What a rule does: `target` Allow, Block or Reject, `reach` which devices.
        #[qinvokable]
        fn rule_decision(self: &DevicesText, target: &QString, reach: &QString) -> QString;

        /// The accessible name of a rule: its `position` from 1, the devices it is about and what it does.
        #[qinvokable]
        fn rule_accessible(
            self: &DevicesText,
            position: i32,
            rule: &QString,
            decision: &QString,
        ) -> QString;

        /// The accessible name of an activity entry: the device, what happened, its port and time.
        #[qinvokable]
        fn activity_accessible(
            self: &DevicesText,
            device: &QString,
            outcome: &QString,
            details: &QString,
        ) -> QString;
    }
}

#[derive(Default)]
pub struct DevicesTextRust;

fn devices(page: Devices) -> QString {
    say(Page::Devices(page))
}

#[expect(
    clippy::unused_self,
    reason = "a Qt invokable has to take self; the words are core's and need no state"
)]
impl ffi::DevicesText {
    fn not_blocked(&self, device: &QString) -> QString {
        devices(Devices::NotBlocked {
            device: device.to_string(),
        })
    }

    fn always_any_of_model(&self, device: &QString) -> QString {
        devices(Devices::AlwaysAnyOfModel {
            device: device.to_string(),
        })
    }

    fn always_only_port(&self, device: &QString, port: &QString) -> QString {
        devices(Devices::AlwaysOnlyPort {
            device: device.to_string(),
            port: port.to_string(),
        })
    }

    fn always_any_port(&self, device: &QString) -> QString {
        devices(Devices::AlwaysAnyPort {
            device: device.to_string(),
        })
    }

    fn device_accessible(
        &self,
        name: &QString,
        kind: &QString,
        link: &QString,
        port: &QString,
        state: &QString,
    ) -> QString {
        devices(Devices::DeviceAccessible(Box::new(Device {
            name: name.to_string(),
            kind: kind.to_string(),
            link: link.to_string(),
            port: port.to_string(),
            state: state.to_string(),
        })))
    }

    fn maker_and_id(&self, maker: &QString, id: &QString) -> QString {
        devices(Devices::MakerAndId {
            maker: maker.to_string(),
            id: id.to_string(),
        })
    }

    fn kind_link_port(&self, kind: &QString, link: &QString, port: &QString) -> QString {
        devices(Devices::KindLinkPort {
            kind: kind.to_string(),
            link: link.to_string(),
            port: port.to_string(),
        })
    }

    fn port(&self, port: &QString) -> QString {
        devices(Devices::Port {
            port: port.to_string(),
        })
    }

    fn rule_decision(&self, target: &QString, reach: &QString) -> QString {
        devices(Devices::RuleDecision {
            target: target.to_string(),
            reach: reach.to_string(),
        })
    }

    fn rule_accessible(&self, position: i32, rule: &QString, decision: &QString) -> QString {
        devices(Devices::RuleAccessible {
            position: count(position),
            rule: rule.to_string(),
            decision: decision.to_string(),
        })
    }

    fn activity_accessible(
        &self,
        device: &QString,
        outcome: &QString,
        details: &QString,
    ) -> QString {
        devices(Devices::ActivityAccessible {
            device: device.to_string(),
            outcome: outcome.to_string(),
            details: details.to_string(),
        })
    }
}
