#pragma once

#include <QtCore/QString>
#include <QtQml/QQmlApplicationEngine>

// Sets the ki18n application domain and installs the localized context, so the engine's QML can call KI18n.i18n and the rest.
void setup_localization(QQmlApplicationEngine& engine, const QString& domain);
