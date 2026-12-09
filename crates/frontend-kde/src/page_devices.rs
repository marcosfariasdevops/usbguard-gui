//! The Devices, Rules and Activity pages: their messages made from values
//! (`usbguard_gui_core::text::pages::devices::Page`), one typed call each.

#![expect(
    clippy::unnecessary_box_returns,
    reason = "cxx-qt makes a boxed constructor for every object, and this one has no state to make it bigger"
)]

use cxx_qt_lib::QString;
use usbguard_gui_core::text::Message;

use crate::text::show;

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

        /// What an entry of the activity says under what happened, in one line: its `port`, when it has one, and
        /// `time`, when it was, as the page writes it.
        #[qinvokable]
        fn activity_details(self: &DevicesText, port: &QString, time: &QString) -> QString;
    }
}

#[derive(Default)]
pub struct DevicesTextRust;

#[expect(
    clippy::unused_self,
    reason = "a Qt invokable has to take self; the words are core's and need no state"
)]
impl ffi::DevicesText {
    fn activity_details(&self, port: &QString, time: &QString) -> QString {
        QString::from(
            show(&Message::activity_details(
                &port.to_string(),
                &time.to_string(),
            ))
            .as_str(),
        )
    }
}
