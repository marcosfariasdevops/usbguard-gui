#pragma once

#include <QtCore/QString>
#include <QtQml/QQmlApplicationEngine>

// Sets the ki18n application domain and installs the localized context, so the engine's QML can call i18n, i18nc, i18np and i18ncp.
void setup_localization(QQmlApplicationEngine& engine, const QString& domain);
