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

use usbguard_gui_core::text::Message;

use crate::text::{count, say_page as say, show};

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

        /// A device's kind, how it is connected (`link`, or empty) and its port, in one line.
        #[qinvokable]
        fn kind_link_port(
            self: &DevicesText,
            kind: &QString,
            link: &QString,
            port: &QString,
        ) -> QString;

        /// What an entry of the activity says under what happened, in one line: its `port`, when it has one, and
        /// `time`, when it was, as the page writes it.
        #[qinvokable]
        fn activity_details(self: &DevicesText, port: &QString, time: &QString) -> QString;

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

    fn kind_link_port(&self, kind: &QString, link: &QString, port: &QString) -> QString {
        devices(Devices::KindLinkPort {
            kind: kind.to_string(),
            link: link.to_string(),
            port: port.to_string(),
        })
    }

    fn activity_details(&self, port: &QString, time: &QString) -> QString {
        QString::from(
            show(&Message::activity_details(
                &port.to_string(),
                &time.to_string(),
            ))
            .as_str(),
        )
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
