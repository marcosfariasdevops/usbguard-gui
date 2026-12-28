#include "src/platform.h"

#include <QtCore/QByteArray>
#include <QtCore/QCoreApplication>
#include <QtCore/QDebug>
#include <QtCore/QDir>
#include <QtCore/QtGlobal>
#include <QtQuickControls2/QQuickStyle>

namespace {

enum class RequestedStyle { DefaultOrDesktop, Union, Other };
enum class FallbackStyle { None, Desktop, Basic };

// Keep the platform's or user's choice unless a KDE style's QML module is unavailable.
constexpr FallbackStyle fallback_style(RequestedStyle requested, bool desktop_installed, bool union_installed)
{
    if (requested == RequestedStyle::Other || (requested == RequestedStyle::Union && union_installed)) {
        return FallbackStyle::None;
    }
    if (desktop_installed) {
        return requested == RequestedStyle::Union ? FallbackStyle::Desktop : FallbackStyle::None;
    }
    return FallbackStyle::Basic;
}

static_assert(fallback_style(RequestedStyle::Union, false, true) == FallbackStyle::None);
static_assert(fallback_style(RequestedStyle::Union, true, true) == FallbackStyle::None);
static_assert(fallback_style(RequestedStyle::Union, true, false) == FallbackStyle::Desktop);
static_assert(fallback_style(RequestedStyle::Union, false, false) == FallbackStyle::Basic);
static_assert(fallback_style(RequestedStyle::DefaultOrDesktop, true, true) == FallbackStyle::None);
static_assert(fallback_style(RequestedStyle::DefaultOrDesktop, false, true) == FallbackStyle::Basic);
static_assert(fallback_style(RequestedStyle::Other, false, false) == FallbackStyle::None);

bool style_installed(const QQmlApplicationEngine& engine, const QString& module)
{
    for (const QString& path : engine.importPathList()) {
        if (QDir(path).exists(module)) {
            return true;
        }
    }
    return false;
}

} // namespace

// why: the style is found by import path and the engine, not Qt, knows the paths; a style that is missing makes the QML fail to load
void default_style_if_desktop_missing(const QQmlApplicationEngine& engine)
{
    const QString desktop = QStringLiteral("org.kde.desktop");
    const QString chosen = QQuickStyle::name();
    // Report the resolved style when an explicit Union trial creates a window, so a screenshot run cannot mistake a fallback for Union.
    if (qEnvironmentVariable("QT_QUICK_CONTROLS_STYLE") == QStringLiteral("org.kde.union")) {
        QObject::connect(&engine, &QQmlApplicationEngine::objectCreated, &engine, [](QObject* object, const QUrl&) {
            if (object) {
                qInfo().noquote() << "usbguard-gui: QtQuick Controls style:" << QQuickStyle::name();
            }
        });
    }
    const RequestedStyle requested = chosen == QStringLiteral("org.kde.union")
        ? RequestedStyle::Union
        : (chosen.isEmpty() || chosen == desktop ? RequestedStyle::DefaultOrDesktop : RequestedStyle::Other);
    switch (fallback_style(
        requested,
        style_installed(engine, QStringLiteral("org/kde/desktop/qmldir")),
        style_installed(engine, QStringLiteral("org/kde/union/qmldir")))) {
    case FallbackStyle::None:
        return;
    case FallbackStyle::Desktop:
        QQuickStyle::setStyle(desktop);
        return;
    case FallbackStyle::Basic:
        QQuickStyle::setStyle(QStringLiteral("Basic"));
        return;
    }
}

void exit_when_load_fails(QQmlApplicationEngine& engine, int code)
{
    // why: queued, so that the exit is taken by exec() once it runs; the load fails before exec() starts
    QObject::connect(
        &engine, &QQmlApplicationEngine::objectCreationFailed, QCoreApplication::instance(),
        [code](const QUrl& url) {
            qCritical().noquote() << "usbguard-gui:" << url.toString() << "did not load";
            QCoreApplication::exit(code);
        },
        Qt::QueuedConnection);
}

// why: Qt 6.11 has no API to give its Wayland platform a token other than this variable (QtGui's native interfaces and the
// KWindowSystem call both end in the same environment write). qputenv holds the lock Qt's own qgetenv takes, but Rust's
// std::env readers on other threads (the store, presets and autostart paths, the setup and active-state paths) take Rust's
// lock, not Qt's, so this write can still race them. It is the only write to the environment after start.
void set_activation_token(const QString& token)
{
    qputenv("XDG_ACTIVATION_TOKEN", token.toUtf8());
}
