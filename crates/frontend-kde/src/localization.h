#pragma once

#include <QtCore/QString>
#include <QtCore/QStringList>
#include <QtQml/QQmlApplicationEngine>

// Sets the ki18n application domain, hands ki18n the languages the shared code picked and the catalog directory it
// searches first (empty for none), and installs the localized context, so the engine's QML can call i18n, i18nc, i18np and
// i18ncp.
void setup_localization(QQmlApplicationEngine& engine, const QString& domain, const QStringList& languages, const QString& localeDir);
