#pragma once

#include <QtCore/QString>
#include <QtQml/QQmlApplicationEngine>

// Falls back to Qt's default QtQuick Controls style when the org.kde.desktop style, which the Plasma platform theme asks for, is
// not installed; with it installed, or another style chosen, nothing changes.
void default_style_if_desktop_missing(const QQmlApplicationEngine& engine);
