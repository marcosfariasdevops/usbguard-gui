#include "src/localization.h"

#include <KI18n/KLocalizedString>

// why: ki18n before 6.8 had no KI18nQml directory; Debian 13 ships 6.13 with the header under KI18n
#if __has_include(<KI18nQml/KLocalizedQmlContext>)
#include <KI18nQml/KLocalizedQmlContext>
#else
#include <KI18n/KLocalizedQmlContext>
#endif

void setup_localization(QQmlApplicationEngine& engine, const QString& domain)
{
    KLocalizedString::setApplicationDomain(domain.toUtf8());
    KLocalization::setupLocalizedContext(&engine);
}
