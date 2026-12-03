// why: the CXX-Qt bridges (`unsafe extern` blocks and the begin_*/end_* model calls) are unsafe by construction
#![expect(unsafe_code, reason = "CXX-Qt bridges are unsafe by construction")]

use cxx_qt_lib::{QGuiApplication, QQmlApplicationEngine, QString, QUrl};
use cxx_qt_lib_extras::QApplication;
use usbguard_gui_core::about;
use usbguard_gui_session::desktop::{self as seam, Claim};

mod active;
mod activity;
mod connection;
mod desktop;
mod editor;
mod helper;
mod identity;
mod localization;
mod lockout;
mod logging;
mod platform;
mod presets;
mod rules;
mod saved;
mod session;
mod settings;
mod setup;
mod text;

const MAIN_QML: &str = "qrc:/qt/qml/dev/marcosfarias/usbguardgui/qml/Main.qml";

fn main() {
    logging::init(std::env::args().any(|arg| arg == "--verbose"));

    // one app per session: a second launch shows the first one's window and ends here
    let token = std::env::var("XDG_ACTIVATION_TOKEN").ok();
    let mut desktop = seam::system(&session::IDENTITY);
    match desktop.claim(token.as_deref()) {
        Claim::Raised => {
            log::info!("already running; asked it to show its window");
            return;
        }
        Claim::Unanswered => {
            eprintln!(
                "usbguard-gui is already running but did not answer; not starting a second one"
            );
            std::process::exit(1);
        }
        Claim::First => {}
        Claim::Alone => log::info!("no session bus: running without the single-instance guard"),
    }
    session::keep(desktop);

    // why: a QApplication, not a QGuiApplication: the Plasma platform theme picks the org.kde.desktop QtQuick Controls style only
    // for one, and that style draws with QStyle (ADR 0018)
    let mut app = QApplication::new();
    if let Some(mut app) = app.as_mut() {
        app.as_mut()
            .set_application_name(&QString::from(about::NAME));
        app.as_mut()
            .set_application_display_name(&QString::from(about::TITLE));
        app.as_mut()
            .set_application_version(&QString::from(about::VERSION));
    }
    QGuiApplication::set_desktop_file_name(&QString::from(session::IDENTITY.app_id));

    let mut engine = QQmlApplicationEngine::new();
    if let Some(mut engine) = engine.as_mut() {
        platform::default_style_if_desktop_missing(&engine);
        localization::setup(engine.as_mut());
        // why: without a window and a tray the process would keep the single-instance name and every later launch would
        // talk to nothing; exiting frees the name
        platform::exit_when_load_fails(engine.as_mut());
        engine.load(&QUrl::from(MAIN_QML));
    }

    if let Some(app) = app.as_mut() {
        std::process::exit(app.exec());
    }
}
