//! The app's identity for the About page, from `core`.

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
        #[qproperty(QString, author, READ, CONSTANT)]
        #[qproperty(QString, author_email, READ, CONSTANT)]
        #[qproperty(QString, copyright, READ, CONSTANT)]
        #[qproperty(QString, license, READ, CONSTANT)]
        type AppIdentity = super::AppIdentityRust;
    }
}

pub struct AppIdentityRust {
    name: QString,
    title: QString,
    app_id: QString,
    version: QString,
    author: QString,
    author_email: QString,
    copyright: QString,
    license: QString,
}

impl Default for AppIdentityRust {
    fn default() -> Self {
        Self {
            name: QString::from(about::NAME),
            title: QString::from(about::TITLE),
            app_id: QString::from(crate::session::IDENTITY.app_id),
            version: QString::from(about::VERSION),
            author: QString::from(about::AUTHOR),
            author_email: QString::from(about::AUTHOR_EMAIL),
            copyright: QString::from(about::COPYRIGHT),
            license: QString::from(about::LICENSE),
        }
    }
}
