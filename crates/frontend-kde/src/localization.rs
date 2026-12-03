//! ki18n for the QML, while the KDE pages still translate their own text: the translation domain, the `i18n*`
//! functions the QML calls, and the languages and catalog directory the shared code picked, so both read the same
//! locale and the same catalog (ADR 0026).

use cxx_qt_lib::{QList, QQmlApplicationEngine, QString, QStringList};
use std::pin::Pin;
use usbguard_gui_core::text::{self, locale};

#[cxx_qt::bridge]
mod ffi {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qstringlist.h");
        type QStringList = cxx_qt_lib::QStringList;
        include!("cxx-qt-lib/qqmlapplicationengine.h");
        type QQmlApplicationEngine = cxx_qt_lib::QQmlApplicationEngine;
        include!("src/localization.h");

        /// Sets the ki18n application domain, its languages and extra catalog directory, and installs the localized
        /// context on the engine.
        fn setup_localization(
            engine: Pin<&mut QQmlApplicationEngine>,
            domain: &QString,
            languages: &QStringList,
            locale_dir: &QString,
        );
    }
}

/// Call before loading any QML: picks the languages (once, for the whole run) and has the engine's QML translate
/// through the same catalogs.
pub fn setup(engine: Pin<&mut QQmlApplicationEngine>) {
    let mut languages = QList::<QString>::default();
    for language in text::current().languages() {
        languages.append(QString::from(language.as_str()));
    }
    let dir = std::env::var(locale::DIR_VARIABLE).unwrap_or_default();
    ffi::setup_localization(
        engine,
        &QString::from(text::DOMAIN),
        &QStringList::from(&languages),
        &QString::from(dir.as_str()),
    );
}
