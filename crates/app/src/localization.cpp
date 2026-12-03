#include "src/localization.h"

#include <KI18n/KLocalizedString>

// why: ki18n before 6.8 had no KI18nQml directory; Debian 13 ships 6.13 with the header under KI18n
#if __has_include(<KI18nQml/KLocalizedQmlContext>)
#include <KI18nQml/KLocalizedQmlContext>
#else
#include <KI18n/KLocalizedQmlContext>
#endif

void setup_localization(QQmlApplicationEngine& engine, const QString& domain, const QStringList& languages, const QString& localeDir)
{
    KLocalizedString::setApplicationDomain(domain.toUtf8());
    if (!localeDir.isEmpty()) {
        KLocalizedString::addDomainLocaleDir(domain.toUtf8(), localeDir);
    }
    // why: the shared code picked the languages (ADR 0026); en_US is ki18n's name for the untranslated text
    KLocalizedString::setLanguages(languages.isEmpty() ? QStringList{QStringLiteral("en_US")} : languages);
    KLocalization::setupLocalizedContext(&engine);
}
