#pragma once

#include <QtCore/QString>
#include <QtQml/QQmlApplicationEngine>

// Falls back to Qt's default QtQuick Controls style when the org.kde.desktop style, which the Plasma platform theme asks for, is
// not installed; with it installed, or another style chosen, nothing changes.
void default_style_if_desktop_missing(const QQmlApplicationEngine& engine);

// Hands an xdg-activation token to Qt's Wayland platform, which reads XDG_ACTIVATION_TOKEN when a window asks to be activated.
void set_activation_token(const QString& token);
