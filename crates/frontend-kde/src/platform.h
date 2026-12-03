#pragma once

#include <QtCore/QString>
#include <QtQml/QQmlApplicationEngine>

// Falls back to Qt's default QtQuick Controls style when the org.kde.desktop style, which the Plasma platform theme asks for, is
// not installed; with it installed, or another style chosen, nothing changes.
void default_style_if_desktop_missing(const QQmlApplicationEngine& engine);

// Ends the app with exit code `code` and a message when the engine fails to create the object it was asked to load. Call before
// load.
void exit_when_load_fails(QQmlApplicationEngine& engine, int code);

// Hands an xdg-activation token to Qt's Wayland platform, which reads XDG_ACTIVATION_TOKEN when a window asks to be activated.
void set_activation_token(const QString& token);
