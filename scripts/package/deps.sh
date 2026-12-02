#!/bin/sh
# Prints the distro packages of the stack (Rust, Qt 6, Kirigami) for a package format, one kind at a time:
#   build       what scripts/package/stage.sh needs to compile, and git, which metainfo.sh reads the release tags with
#   runtime     what the app needs to start (the QML modules, which linking does not reveal), plus DEPS_<format> from
#               packaging/package.env (comma-separated, each in the format's own syntax); the shared libraries are
#               found from the binary by scripts/package/native.sh. One entry per line, since an entry such as
#               "usbguard (>= 1.1.2)" holds spaces
#   recommends  what makes it look right but is not needed to start (the desktop QtQuick Controls style)
# sh scripts/package/deps.sh build|runtime|recommends deb|rpm|arch
set -eu
cd "$(dirname "$0")/../.."
. packaging/package.env
lines() { printf '%s\n' "$1" | tr -s ' ' '\n' | sed '/^$/d'; }
extra() { printf '%s\n' "$1" | tr ',' '\n' | sed 's/^ *//; s/ *$//; /^$/d'; }
case $1-$2 in
  build-deb) echo ca-certificates git rustup g++ make pkgconf qt6-base-dev qt6-declarative-dev qt6-declarative-dev-tools libkf6i18n-dev dpkg-dev ;;
  build-rpm) echo git-core cargo rust gcc-c++ make qt6-qtbase-devel qt6-qtdeclarative-devel kf6-ki18n-devel rpm-build ;;
  build-arch) echo git rust gcc make pkgconf qt6-base qt6-declarative ki18n base-devel ;;
  runtime-deb) lines "qml6-module-org-kde-kirigami qml6-module-qtquick qml6-module-qtquick-controls qml6-module-qtquick-layouts \
    qml6-module-qtquick-templates qml6-module-qtquick-window qml6-module-qtqml-workerscript qml6-module-qtquick-dialogs qml6-module-qtcore"; extra "$DEPS_DEB" ;;
  runtime-rpm) lines "kf6-kirigami qt6-qtdeclarative"; extra "$DEPS_RPM" ;;
  runtime-arch) lines "kirigami qt6-declarative"; extra "$DEPS_ARCH" ;;
  recommends-deb) echo qml6-module-org-kde-desktop ;;
  recommends-rpm) echo kf6-qqc2-desktop-style ;;
  recommends-arch) echo qqc2-desktop-style ;;
  *) echo "usage: sh scripts/package/deps.sh build|runtime|recommends deb|rpm|arch" >&2; exit 2 ;;
esac
