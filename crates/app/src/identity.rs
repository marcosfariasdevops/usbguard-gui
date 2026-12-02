//! The app's identity for the About page, from `core`.

// why: clippy flags the boxed Rust struct in the code cxx-qt generates for the QObject, which is not ours to change
#![allow(clippy::unnecessary_box_returns)]

use cxx_qt_lib::QString;
use usbguard_gui_core::about;

#[cxx_qt::bridge]
mod ffi {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    #[auto_cxx_name]
    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qproperty(QString, name, READ, CONSTANT)]
        #[qproperty(QString, title, READ, CONSTANT)]
        #[qproperty(QString, app_id, READ, CONSTANT)]
        #[qproperty(QString, version, READ, CONSTANT)]
        #[qproperty(QString, homepage, READ, CONSTANT)]
        #[qproperty(QString, bug_address, READ, CONSTANT)]
        #[qproperty(QString, author, READ, CONSTANT)]
        #[qproperty(QString, author_email, READ, CONSTANT)]
        #[qproperty(QString, copyright, READ, CONSTANT)]
        type AppIdentity = super::AppIdentityRust;
    }
}

pub struct AppIdentityRust {
    name: QString,
    title: QString,
    app_id: QString,
    version: QString,
    homepage: QString,
    bug_address: QString,
    author: QString,
    author_email: QString,
    copyright: QString,
}

impl Default for AppIdentityRust {
    fn default() -> Self {
        Self {
            name: QString::from(about::NAME),
            title: QString::from(about::TITLE),
            app_id: QString::from(about::APP_ID),
            version: QString::from(about::VERSION),
            homepage: QString::from(about::HOMEPAGE),
            bug_address: QString::from(about::BUG_ADDRESS),
            author: QString::from(about::AUTHOR),
            author_email: QString::from(about::AUTHOR_EMAIL),
            copyright: QString::from(about::COPYRIGHT),
        }
    }
}
