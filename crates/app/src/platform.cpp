#include "src/platform.h"

#include <QtCore/QByteArray>
#include <QtCore/QDir>
#include <QtCore/QtGlobal>
#include <QtQuickControls2/QQuickStyle>

bool engine_has_root(const QQmlApplicationEngine& engine)
{
    return !engine.rootObjects().isEmpty();
}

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

// why: Qt 6 has no API to give its Wayland platform a token other than this variable. qputenv takes the lock that Qt's own
// qgetenv and qEnvironmentVariable take, which Rust's set_var does not, and it is the only write to the environment after
// start. Only a getenv outside Qt (libc, Mesa, libwayland) on another thread can still race it.
void set_activation_token(const QString& token)
{
    qputenv("XDG_ACTIVATION_TOKEN", token.toUtf8());
}
