//! ki18n for the QML: the translation domain and the `KI18n` functions the QML calls. See ADR 0006.

use cxx_qt_lib::{QQmlApplicationEngine, QString};
use std::pin::Pin;

#[cxx_qt::bridge]
mod ffi {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qqmlapplicationengine.h");
        type QQmlApplicationEngine = cxx_qt_lib::QQmlApplicationEngine;
        include!("src/localization.h");

        /// Sets the ki18n application domain and installs the localized context on the engine.
        fn setup_localization(engine: Pin<&mut QQmlApplicationEngine>, domain: &QString);
    }
}

/// Call before loading any QML: the engine's QML then translates through the `domain` catalogs.
pub fn setup(engine: Pin<&mut QQmlApplicationEngine>, domain: &str) {
    ffi::setup_localization(engine, &QString::from(domain));
}
