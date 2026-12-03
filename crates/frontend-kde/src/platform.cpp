#include "src/platform.h"

#include <QtCore/QByteArray>
#include <QtCore/QCoreApplication>
#include <QtCore/QDir>
#include <QtCore/QtGlobal>
#include <QtQuickControls2/QQuickStyle>

// why: the style is found by import path and the engine, not Qt, knows the paths; a style that is missing makes the QML fail to load
void default_style_if_desktop_missing(const QQmlApplicationEngine& engine)
{
    const QString desktop = QStringLiteral("org.kde.desktop");
    const QString chosen = QQuickStyle::name();
    if (!chosen.isEmpty() && chosen != desktop) {
        return;
    }
    for (const QString& path : engine.importPathList()) {
        if (QDir(path).exists(QStringLiteral("org/kde/desktop/qmldir"))) {
            return;
        }
    }
    QQuickStyle::setStyle(QStringLiteral("Basic"));
}

void exit_when_load_fails(QQmlApplicationEngine& engine, int code)
{
    // why: queued, so that the exit is taken by exec() once it runs; the load fails before exec() starts
    QObject::connect(
        &engine, &QQmlApplicationEngine::objectCreationFailed, QCoreApplication::instance(),
        [code](const QUrl& url) {
            qCritical().noquote() << "usbguard-gui:" << url.toString() << "did not load";
            QCoreApplication::exit(code);
        },
        Qt::QueuedConnection);
}

// why: Qt 6.11 has no API to give its Wayland platform a token other than this variable (QtGui's native interfaces and the
// KWindowSystem call both end in the same environment write). qputenv holds the lock Qt's own qgetenv takes, but Rust's
// std::env readers on other threads (the store, presets and autostart paths, the setup and active-state paths) take Rust's
// lock, not Qt's, so this write can still race them. It is the only write to the environment after start.
void set_activation_token(const QString& token)
{
    qputenv("XDG_ACTIVATION_TOKEN", token.toUtf8());
}
