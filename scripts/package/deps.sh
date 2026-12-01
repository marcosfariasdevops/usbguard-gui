#!/bin/sh
# Prints the distro packages of the stack (Rust, Qt 6, Kirigami) for a package format, one kind at a time:
#   build       what scripts/package/stage.sh needs to compile
#   runtime     what the app needs to start (the QML modules, which linking does not reveal), plus DEPS_<format> from
#               packaging/package.env; the shared libraries are found from the binary by scripts/package/native.sh
#   recommends  what makes it look right but is not needed to start (the desktop QtQuick Controls style)
# sh scripts/package/deps.sh build|runtime|recommends deb|rpm|arch
set -eu
cd "$(dirname "$0")/../.."
. packaging/package.env
case $1-$2 in
  build-deb) echo ca-certificates rustup g++ make pkgconf qt6-base-dev qt6-declarative-dev qt6-declarative-dev-tools dpkg-dev ;;
  build-rpm) echo cargo rust gcc-c++ make qt6-qtbase-devel qt6-qtdeclarative-devel rpm-build ;;
  build-arch) echo rust gcc make pkgconf qt6-base qt6-declarative base-devel ;;
  runtime-deb) echo qml6-module-org-kde-kirigami qml6-module-qtquick qml6-module-qtquick-controls qml6-module-qtquick-layouts \
    qml6-module-qtquick-templates qml6-module-qtquick-window qml6-module-qtqml-workerscript $DEPS_DEB ;;
  runtime-rpm) echo kf6-kirigami qt6-qtdeclarative $DEPS_RPM ;;
  runtime-arch) echo kirigami qt6-declarative $DEPS_ARCH ;;
  recommends-deb) echo qml6-module-org-kde-desktop ;;
  recommends-rpm) echo kf6-qqc2-desktop-style ;;
  recommends-arch) echo qqc2-desktop-style ;;
  *) echo "usage: sh scripts/package/deps.sh build|runtime|recommends deb|rpm|arch" >&2; exit 2 ;;
esac
