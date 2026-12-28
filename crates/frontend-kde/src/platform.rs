//! Small Qt calls with no cxx-qt-lib binding: the style fallback, whether the QML came up, and the activation token for a raise.

use core::pin::Pin;
use cxx_qt_lib::{QQmlApplicationEngine, QString};

#[cxx_qt::bridge]
mod ffi {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qqmlapplicationengine.h");
        type QQmlApplicationEngine = cxx_qt_lib::QQmlApplicationEngine;
        include!("src/platform.h");

        fn default_style_if_desktop_missing(engine: &QQmlApplicationEngine);
        fn report_loaded_style(engine: &QQmlApplicationEngine);
        fn exit_when_load_fails(engine: Pin<&mut QQmlApplicationEngine>, code: i32);
        fn set_activation_token(token: &QString);
    }
}

/// Call before loading any QML: missing Union or desktop styles give way to desktop or Basic instead of failing the load.
pub fn default_style_if_desktop_missing(engine: &QQmlApplicationEngine) {
    ffi::default_style_if_desktop_missing(engine);
}

/// Reports the resolved style on stderr when explicitly requested and the QML has loaded.
pub fn report_loaded_style(engine: &QQmlApplicationEngine) {
    ffi::report_loaded_style(engine);
}

/// Call before loading any QML: a load that fails ends the app with exit code `code` and a message, which frees the single-instance name.
pub fn exit_when_load_fails(engine: Pin<&mut QQmlApplicationEngine>, code: i32) {
    ffi::exit_when_load_fails(engine, code);
}

/// Gives Qt the token the next window activation presents to the compositor, without touching the environment from Rust.
pub fn set_activation_token(token: &str) {
    ffi::set_activation_token(&QString::from(token));
}
