//! Small Qt calls with no cxx-qt-lib binding: the style fallback.

use cxx_qt_lib::QQmlApplicationEngine;

#[cxx_qt::bridge]
mod ffi {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qqmlapplicationengine.h");
        type QQmlApplicationEngine = cxx_qt_lib::QQmlApplicationEngine;
        include!("src/platform.h");

        fn default_style_if_desktop_missing(engine: &QQmlApplicationEngine);
    }
}

/// Call before loading any QML: a missing `org.kde.desktop` style gives way to Qt's default one instead of failing the load.
pub fn default_style_if_desktop_missing(engine: &QQmlApplicationEngine) {
    ffi::default_style_if_desktop_missing(engine);
}
