//! The window, the banners and the shared pieces: their messages made from values
//! (`usbguard_gui_core::text::pages::app::Page`), one typed call each.

#![expect(
    clippy::unnecessary_box_returns,
    reason = "cxx-qt makes a boxed constructor for every object, and this one has no state to make it bigger"
)]

use cxx_qt_lib::QString;
use usbguard_gui_core::text::pages::{Page, app::Page as App};

use crate::text::{count, say_page as say};

#[cxx_qt::bridge]
mod ffi {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        /// The window, the banners and the shared pieces: their words made from values.
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        type AppText = super::AppTextRust;

        /// What Locked would stop: `names` the input devices, one per line.
        #[qinvokable]
        fn locked(self: &AppText, names: &QString) -> QString;

        /// The protection state was not changed: `detail` is the system's error message.
        #[qinvokable]
        fn not_changed(self: &AppText, detail: &QString) -> QString;

        /// What Paused means: `left` how long it has left in words, or empty; `helper` whether the helper is there.
        #[qinvokable]
        fn paused_banner(self: &AppText, left: &QString, helper: bool) -> QString;

        /// The version of USBGuard is not supported: `detail` is what is missing.
        #[qinvokable]
        fn not_supported(self: &AppText, detail: &QString) -> QString;

        /// Not connected: `detail` is the system's error message.
        #[qinvokable]
        fn not_connected(self: &AppText, detail: &QString) -> QString;

        /// A command to copy, by what it is for.
        #[qinvokable]
        fn command(self: &AppText, label: &QString) -> QString;

        /// The heading over `count` broad rules.
        #[qinvokable]
        fn broad_rules(self: &AppText, count: i32) -> QString;

        /// The `count` broad rules not listed.
        #[qinvokable]
        fn broad_rules_more(self: &AppText, count: i32) -> QString;
    }
}

#[derive(Default)]
pub struct AppTextRust;

fn app(page: App) -> QString {
    say(Page::App(page))
}

#[expect(
    clippy::unused_self,
    reason = "a Qt invokable has to take self; the words are core's and need no state"
)]
impl ffi::AppText {
    fn locked(&self, names: &QString) -> QString {
        app(App::Locked {
            names: names.to_string(),
        })
    }

    fn not_changed(&self, detail: &QString) -> QString {
        app(App::NotChanged {
            detail: detail.to_string(),
        })
    }

    fn paused_banner(&self, left: &QString, helper: bool) -> QString {
        app(App::PausedBanner {
            left: left.to_string(),
            helper,
        })
    }

    fn not_supported(&self, detail: &QString) -> QString {
        app(App::NotSupported {
            detail: detail.to_string(),
        })
    }

    fn not_connected(&self, detail: &QString) -> QString {
        app(App::NotConnected {
            detail: detail.to_string(),
        })
    }

    fn command(&self, label: &QString) -> QString {
        app(App::Command {
            label: label.to_string(),
        })
    }

    fn broad_rules(&self, n: i32) -> QString {
        app(App::BroadRules { count: count(n) })
    }

    fn broad_rules_more(&self, n: i32) -> QString {
        app(App::BroadRulesMore { count: count(n) })
    }
}
