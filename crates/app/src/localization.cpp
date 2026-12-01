#include "src/localization.h"

#include <KI18n/KLocalizedString>
#include <KI18nQml/KLocalizedQmlContext>

void setup_localization(QQmlApplicationEngine& engine, const QString& domain)
{
    KLocalizedString::setApplicationDomain(domain.toUtf8());
    KLocalization::setupLocalizedContext(&engine);
}
