#pragma once

#include <QtCore/QString>
#include <QtQml/QQmlApplicationEngine>

// True when the engine created at least one root object, that is, when the QML it was asked to load came up.
bool engine_has_root(const QQmlApplicationEngine& engine);

// Falls back to Qt's default QtQuick Controls style when the org.kde.desktop style, which the Plasma platform theme asks for, is
// not installed; with it installed, or another style chosen, nothing changes.
void default_style_if_desktop_missing(const QQmlApplicationEngine& engine);

// Hands an xdg-activation token to Qt's Wayland platform, which reads XDG_ACTIVATION_TOKEN when a window asks to be activated.
void set_activation_token(const QString& token);
