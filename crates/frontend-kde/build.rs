use cxx_qt_build::{CxxQtBuilder, QmlModule};

const QML_MODULE: &str = "dev.marcosfarias.usbguardgui";

fn main() {
    CxxQtBuilder::new_qml_module(
        QmlModule::new(QML_MODULE)
            // why: the generated type information names QAbstractListModel as the base of DaemonConnection, which qmllint finds only in this module
            .depend("QtQml.Models")
            .qml_files([
                "qml/Main.qml",
                "qml/SessionBanner.qml",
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
    .cpp_file("src/platform.cpp")
    .qt_module("Gui")
    .qt_module("Widgets")
    .qt_module("QuickControls2")
    .qt_module("Qml")
    .build();
}
