#pragma once

#include <QtCore/QString>
#include <QtQml/QQmlApplicationEngine>

// Honors the selected QtQuick Controls style. Missing Union falls back to the desktop style, then Basic; missing desktop falls
// back to Basic. Other explicit styles are left alone.
void default_style_if_desktop_missing(const QQmlApplicationEngine& engine);

// Reports the resolved style on stderr after a successful QML load, for an explicit screenshot trial.
void report_loaded_style(const QQmlApplicationEngine& engine);

// Ends the app with exit code `code` and a message when the engine fails to create the object it was asked to load. Call before
// load.
void exit_when_load_fails(QQmlApplicationEngine& engine, int code);

// Hands an xdg-activation token to Qt's Wayland platform, which reads XDG_ACTIVATION_TOKEN when a window asks to be activated.
void set_activation_token(const QString& token);
