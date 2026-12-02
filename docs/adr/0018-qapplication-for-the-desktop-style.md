# 0018: A QApplication, so Plasma's own QtQuick Controls style applies

Status: accepted, 2026-12-02; amends [ADR 0002](0002-stack.md) and [ADR 0008](0008-desktop-integration.md).

## Context
The app was a `QGuiApplication`. The Plasma platform theme selects the `org.kde.desktop` QtQuick Controls style only for a `QApplication`, and that style draws with `QStyle`, which needs one. So on Plasma the app ran with Breeze's QQC2 style or Fusion and did not look like the other KDE apps, although the packages recommend `qqc2-desktop-style` (#136).

## Decision
- `main` creates a `QApplication` (`cxx-qt-lib-extras`) and links Qt Widgets. The style is left to the platform theme, so it is `org.kde.desktop` on Plasma without `QT_QUICK_CONTROLS_STYLE`; where that style is not installed Qt falls back to its default style and the app starts as before.
- Qt Widgets is a build dependency of every package and a runtime dependency (found from the binary by `scripts/package/native.sh`). The development files come with Qt base's development package on each distro; the Flatpak's KDE runtime ships the library. `scripts/package/deps.sh` and the manifest need no new entry.
- The app still draws no widgets itself: the QML is Kirigami and QtQuick Controls, and the tray and notifications stay in Rust ([ADR 0008](0008-desktop-integration.md)), which says why KDE's own widget-based classes were not used for them. That reason holds; only the `QGuiApplication` it names is gone.

## Consequences
- Every package carries `libQt6Widgets`; the cost is a library the Qt base install already holds.
- `scripts/package/screenshots.sh` still forces the style by environment: its Xvfb session has no Plasma platform theme to choose it.

## Alternatives
- Keep `QGuiApplication` and force `QT_QUICK_CONTROLS_STYLE=org.kde.desktop`: the style then fails to draw without a `QApplication`.
