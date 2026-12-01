use cxx_qt_build::{CxxQtBuilder, QmlModule};

const QML_MODULE: &str = "dev.marcosfarias.usbguardgui";

fn main() {
    // why: KDE Frameworks ship no pkg-config files; their headers sit under one directory, KI18n/ and KI18nQml/ inside
    let kf6_include =
        std::env::var("KF6_INCLUDE_DIR").unwrap_or_else(|_| "/usr/include/KF6".into());
    let qt_include = std::path::PathBuf::from(
        std::env::var("QT_INCLUDE_DIR").unwrap_or_else(|_| "/usr/include/qt6".into()),
    );
    println!("cargo::rerun-if-env-changed=KF6_INCLUDE_DIR");
    println!("cargo::rerun-if-env-changed=QT_INCLUDE_DIR");
    println!("cargo::rustc-link-lib=KF6I18n");
    println!("cargo::rustc-link-lib=KF6I18nQml");

    // why: cc_builder is unsafe because the closure gets cxx-qt's whole cc::Build; this one only adds an include path
    unsafe {
        CxxQtBuilder::new_qml_module(QmlModule::new(QML_MODULE).qml_files(["qml/Main.qml"]))
            .file("src/localization.rs")
            .cpp_file("src/localization.cpp")
            .qt_module("Gui")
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
}
