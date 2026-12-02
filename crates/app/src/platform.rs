//! Small Qt calls with no cxx-qt-lib binding: the style fallback, whether the QML came up, and the activation token for a raise.

use cxx_qt_lib::{QQmlApplicationEngine, QString};

#[cxx_qt::bridge]
mod ffi {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qqmlapplicationengine.h");
        type QQmlApplicationEngine = cxx_qt_lib::QQmlApplicationEngine;
        include!("src/platform.h");

        fn engine_has_root(engine: &QQmlApplicationEngine) -> bool;
        fn default_style_if_desktop_missing(engine: &QQmlApplicationEngine);
        fn set_activation_token(token: &QString);
    }
}

/// Whether `engine` holds a root object, that is, whether the QML it loaded came up.
pub fn has_root(engine: &QQmlApplicationEngine) -> bool {
    ffi::engine_has_root(engine)
}

/// Call before loading any QML: a missing `org.kde.desktop` style gives way to Qt's default one instead of failing the load.
pub fn default_style_if_desktop_missing(engine: &QQmlApplicationEngine) {
    ffi::default_style_if_desktop_missing(engine);
}

/// Gives Qt the token the next window activation presents to the compositor, without touching the environment from Rust.
pub fn set_activation_token(token: &str) {
    ffi::set_activation_token(&QString::from(token));
}
