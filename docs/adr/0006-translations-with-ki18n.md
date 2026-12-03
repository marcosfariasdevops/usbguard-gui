# 0006: Translate with ki18n, extract with xgettext

Status: superseded by [ADR 0026](0026-user-facing-text-in-core.md), 2026-12-02: all user-facing text lives in the shared crates, in one gettext catalog, and ki18n goes. Was accepted, 2026-12-01.

## Context
Issues already used several words for one thing, and a string added without a translation call has to be found and wrapped later, one file at a time. A KDE app is translated by KDE's own tooling and catalogs: gettext `.po` files, `i18n` calls with a context and plural forms, and the `<name>.mo` catalog found under `share/locale`. [ADR 0002](0002-stack.md) gives a Cargo build with no CMake, so the usual `ki18n_install` and `Messages.sh` with `extractrc` are not available.

## Decision
- The QML translates with ki18n and calls `i18n`, `i18nc`, `i18np` and `i18ncp`, never `qsTr`: ki18n takes a context for the translators, plurals that work in every language, and the placeholders KDE's translators know. The functions come from the engine's root context, so qmllint cannot see them and `Main.qml` disables its `unqualified` warning with a `why:` comment; the `KI18n.i18n*` form that qmllint can check needs ki18n 6.21 and its `org.kde.ki18n` QML module, which Debian 13 (ki18n 6.13) lacks.
- A small C++ file, `crates/frontend-kde/src/localization.cpp`, with its bridge `crates/frontend-kde/src/localization.rs`, sets the ki18n domain (the app's name, `usbguard-gui`) and installs the localized context on the QML engine with `KLocalization::setupLocalizedContext`. `build.rs` compiles it with the KDE Frameworks headers (`KF6_INCLUDE_DIR`, default `/usr/include/KF6`) and links `KF6I18n` and `KF6I18nQml`. Nothing else in Rust calls ki18n.
- Every message has a context that starts with a KUIT marker (`@action:button`, `@title:window`, `@info:placeholder`, `@label`, `@info:tooltip`) and, where a word is ambiguous, says what it stands for. Words are the ones in [the glossary](../glossary.md).
- Text a user reads is made in QML. Rust hands QML values and typed errors, and the QML turns them into sentences, so there is one place to translate. A Rust string a user would read needs a new decision.
- `scripts/i18n/extract.sh` runs `xgettext` over the QML with the ki18n keywords and writes `po/usbguard-gui.pot` (no creation date, so it changes only with the strings), then merges it into every `po/<lang>.po`. `scripts/check/i18n.sh`, a CI step, fails on a string literal in a user-visible QML property (`text`, `title`, `placeholderText`, `ToolTip.text`, `Accessible.name`, `Kirigami.FormData.label`, and the like), on `qsTr`, and while the committed template differs from what extraction gives.
- The dev image has `kf6-ki18n-devel` and `gettext`.

## Consequences
- A new string is one `i18nc` call and one run of `extract.sh`; forgetting either fails CI.
- The check reads one line per property; a value over several lines is not read, so write it on one line or build it from one call.
- No translation ships yet. The first `po/<lang>.po` also needs its `.mo` installed under `share/locale/<lang>/LC_MESSAGES/usbguard-gui.mo` by the packages and the Flatpak ([ADR 0003](0003-packaging-and-releases.md)), whose build needs `msgfmt`.
- The packages need ki18n's development files at build time and its libraries at run time (found from the binary); `scripts/package/deps.sh` names the build package. `build.rs` asks `qmake` for Qt's header directory, since Debian and Ubuntu put it under a per-architecture path.
- The app crate depends on `cxx` directly, which the `cxx_qt::bridge` macro needs in a crate of its own.

## Alternatives
- `qsTr` with Qt Linguist: no KDE catalogs, no context or plural convention, and a second tool chain beside KDE's translators.
- The deprecated C++ `KLocalizedContext`: replaced by `KLocalization::setupLocalizedContext`, which the shim calls.
- Translating in Rust (gettext or Fluent): a second catalog format beside the QML's, with no gain while all text is in QML.
