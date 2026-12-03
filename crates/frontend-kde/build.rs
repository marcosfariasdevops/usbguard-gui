#![expect(unsafe_code, reason = "CxxQtBuilder::cc_builder is an unsafe fn")]

use cxx_qt_build::{CxxQtBuilder, QmlModule};

const QML_MODULE: &str = "dev.marcosfarias.usbguardgui";

/// Where Qt keeps its headers: `QT_INCLUDE_DIR`, else what qmake says (Debian and Ubuntu use a per-architecture directory).
fn qt_include_dir() -> std::path::PathBuf {
    if let Ok(dir) = std::env::var("QT_INCLUDE_DIR") {
        return dir.into();
    }
    let qmakes = std::env::var("QMAKE").map_or_else(
        |_| vec!["qmake6".into(), "qmake".into()],
        |qmake| vec![qmake],
    );
    for qmake in qmakes {
        if let Ok(out) = std::process::Command::new(qmake)
            .args(["-query", "QT_INSTALL_HEADERS"])
            .output()
            && out.status.success()
        {
            return String::from_utf8_lossy(&out.stdout).trim().into();
        }
    }
    "/usr/include/qt6".into()
}

fn main() {
    // why: KDE Frameworks ship no pkg-config files; their headers sit under one directory, KI18n/ and KI18nQml/ inside
    let kf6_include =
        std::env::var("KF6_INCLUDE_DIR").unwrap_or_else(|_| "/usr/include/KF6".into());
    let qt_include = qt_include_dir();
    println!("cargo::rerun-if-env-changed=KF6_INCLUDE_DIR");
    println!("cargo::rerun-if-env-changed=QT_INCLUDE_DIR");

    // why: cc_builder is unsafe because the closure gets cxx-qt's whole cc::Build; this one only adds an include path
    // SAFETY: the closure only calls `include` on the cc::Build it is given, and keeps no reference to it.
    unsafe {
        CxxQtBuilder::new_qml_module(
            QmlModule::new(QML_MODULE)
                // why: the generated type information names QAbstractListModel as the base of DaemonConnection, which qmllint finds only in this module
                .depend("QtQml.Models")
                .qml_files([
                    "qml/Main.qml",
                    "qml/ConnectionBanner.qml",
                    "qml/DevicesPage.qml",
                    "qml/RulesPage.qml",
                    "qml/CommandBox.qml",
                    "qml/GuidePage.qml",
                    "qml/NotInstalledPage.qml",
                    "qml/NotRunningPage.qml",
                    "qml/IncompatiblePage.qml",
                    "qml/ReadsDeniedPage.qml",
                    "qml/GeneratePolicyPage.qml",
                    "qml/InterruptedChangePage.qml",
                    "qml/ProtectionBanner.qml",
                    "qml/SettingsPage.qml",
                    "qml/PresetsPage.qml",
                    "qml/PresetRulesPage.qml",
                    "qml/PresetTextPage.qml",
                    "qml/PortsPage.qml",
                    "qml/ActivityPage.qml",
                    "qml/PlainMessage.qml",
                    "qml/BroadRules.qml",
                    "qml/PlainPromptDialog.qml",
                ]),
        )
        .file("src/active.rs")
        .file("src/activity.rs")
        .file("src/connection.rs")
        .file("src/desktop.rs")
        .file("src/editor.rs")
        .file("src/setup.rs")
        .file("src/identity.rs")
        .file("src/localization.rs")
        .file("src/lockout.rs")
        .file("src/page_app.rs")
        .file("src/page_devices.rs")
        .file("src/page_guide.rs")
        .file("src/page_ports_settings.rs")
        .file("src/page_presets.rs")
        .file("src/words.rs")
        .file("src/platform.rs")
        .file("src/presets.rs")
        .file("src/rules.rs")
        .file("src/settings.rs")
        .cpp_file("src/localization.cpp")
        .cpp_file("src/platform.cpp")
        .qt_module("Gui")
        .qt_module("Widgets")
        .qt_module("QuickControls2")
        .qt_module("Qml")
        .cc_builder(|cc| {
            // why: the KF6 headers include their siblings and the generated *_export.h by bare name, and ki18n includes
            // <qqmlintegration.h> without its module directory
            cc.include(qt_include.join("QtQmlIntegration"));
            for dir in ["", "KI18n", "KI18nQml"] {
                cc.include(std::path::Path::new(&kf6_include).join(dir));
            }
        })
        .build();
    }
    // why: after build(), which emits the static library that calls ki18n: GNU ld with --as-needed drops a shared library
    // named before the objects that need it
    println!("cargo::rustc-link-lib=KF6I18n");
    println!("cargo::rustc-link-lib=KF6I18nQml");
}
