use cxx_qt_lib::{QGuiApplication, QQmlApplicationEngine, QString, QUrl};
use usbguard_gui_core::about;
use usbguard_gui_core::desktop::instance::{self, Claim};

mod active;
mod activity;
mod connection;
mod desktop;
mod editor;
mod identity;
mod localization;
mod logging;
mod presets;
mod rules;
mod settings;
mod setup;

const MAIN_QML: &str = "qrc:/qt/qml/dev/marcosfarias/usbguardgui/qml/Main.qml";

fn main() {
    logging::init(std::env::args().any(|arg| arg == "--verbose"));

    // one app per session: a second launch shows the first one's window and ends here
    let token = std::env::var("XDG_ACTIVATION_TOKEN").ok();
    match instance::claim(token.as_deref()) {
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
        Claim::First(owner) => desktop::keep(owner),
        Claim::Alone => log::info!("no session bus: running without the single-instance guard"),
    }

    let mut app = QGuiApplication::new();
    if let Some(mut app) = app.as_mut() {
        app.as_mut()
            .set_application_name(&QString::from(about::NAME));
        app.as_mut()
            .set_application_display_name(&QString::from(about::TITLE));
        app.as_mut()
            .set_application_version(&QString::from(about::VERSION));
    }
    QGuiApplication::set_desktop_file_name(&QString::from(about::APP_ID));

    let mut engine = QQmlApplicationEngine::new();
    if let Some(mut engine) = engine.as_mut() {
        localization::setup(engine.as_mut(), about::NAME);
        engine.load(&QUrl::from(MAIN_QML));
    }

    if let Some(app) = app.as_mut() {
        std::process::exit(app.exec());
    }
}
