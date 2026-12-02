#include "src/platform.h"

#include <QtCore/QByteArray>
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
