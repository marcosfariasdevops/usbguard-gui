#!/bin/sh
# Prints the distro packages a package format needs, one kind at a time:
#   build <format> [frontend]       what scripts/package/stage.sh needs to compile the frontend (default kde), the Helper and the
#                                   catalog (gettext), and git, which metainfo.sh reads the release tags with
#   runtime <format> <package>      what a package needs to start, for the package kde (the frontend's: the QML modules, which
#                                   linking does not reveal), gnome (GTK 4 and libadwaita, named so that CI's package-try image,
#                                   which installs with no repository, holds the libraries the binary links), helper or common; the frontend and the Helper add DEPS_<format> from
#                                   packaging/package.env (comma-separated, each in the format's own syntax). The shared libraries
#                                   are found from the binaries and the packages' dependencies on each other are added by
#                                   scripts/package/native.sh. One entry per line, since an entry such as "usbguard (>= 1.1.2)" holds spaces
#   recommends <format> <package>   what makes it look right but is not needed to start (the desktop QtQuick Controls style)
#   try <format> [frontend]         the runtime entries of the frontend's, the Helper's and the catalog's packages together: what
#                                   CI's package-try image holds (scripts/package/ci-image.sh, ADR 0027)
# A new frontend is a line in each case below.
# sh scripts/package/deps.sh build|runtime|recommends|try deb|rpm|arch [frontend|helper|common]
set -eu
cd "$(dirname "$0")/../.."
. packaging/package.env
lines() { printf '%s\n' "$1" | tr -s ' ' '\n' | sed '/^$/d'; }
extra() { printf '%s\n' "$1" | tr ',' '\n' | sed 's/^ *//; s/ *$//; /^$/d'; }
usage() { echo "usage: sh scripts/package/deps.sh build|runtime|recommends|try deb|rpm|arch [frontend|helper|common]" >&2; exit 2; }
kind=${1:-} format=${2:-} part=${3:-kde}
case $kind-$format in build-deb | build-rpm | build-arch | runtime-* | recommends-* | try-deb | try-rpm | try-arch) ;; *) usage ;; esac
case $kind in
  try)
    for package in "$part" helper common; do sh "$0" runtime "$format" "$package"; done ;;
  build)
    # the shared crates, the Helper, the catalog and the package tools
    case $format in
      deb) shared="ca-certificates git rustup gcc make pkgconf gettext dpkg-dev" ;;
      rpm) shared="git-core cargo rust gcc make gettext rpm-build" ;;
      arch) shared="git rust gcc make pkgconf gettext base-devel" ;;
    esac
    case $part-$format in
      kde-deb) toolkit="g++ qt6-base-dev qt6-declarative-dev qt6-declarative-dev-tools" ;;
      kde-rpm) toolkit="gcc-c++ qt6-qtbase-devel qt6-qtdeclarative-devel" ;;
      kde-arch) toolkit="qt6-base qt6-declarative" ;;
      gnome-deb) toolkit="libgtk-4-dev libadwaita-1-dev blueprint-compiler" ;;
      gnome-rpm) toolkit="gtk4-devel libadwaita-devel blueprint-compiler" ;;
      gnome-arch) toolkit="gtk4 libadwaita blueprint-compiler" ;;
      *) echo "no build dependencies for the frontend $part" >&2; exit 2 ;;
    esac
    echo "$shared $toolkit" ;;
  runtime)
    case $format in deb) tool=$DEPS_DEB ;; rpm) tool=$DEPS_RPM ;; *) tool=$DEPS_ARCH ;; esac
    case $part-$format in
      kde-deb) lines "qml6-module-org-kde-kirigami qml6-module-qtquick qml6-module-qtquick-controls qml6-module-qtquick-layouts \
        qml6-module-qtquick-templates qml6-module-qtquick-window qml6-module-qtqml-workerscript qml6-module-qtquick-dialogs qml6-module-qtcore"; extra "$tool" ;;
      kde-rpm) lines "kf6-kirigami qt6-qtdeclarative"; extra "$tool" ;;
      kde-arch) lines "kirigami qt6-declarative"; extra "$tool" ;;
      # GTK 4 and libadwaita are linked, so the packages' tools find them from the binary
      gnome-deb) lines "libgtk-4-1 libadwaita-1-0"; extra "$tool" ;;
      gnome-rpm | gnome-arch) lines "gtk4 libadwaita"; extra "$tool" ;;
      helper-deb | helper-rpm | helper-arch) extra "$tool" ;;
      common-deb | common-rpm | common-arch) ;;
      *) usage ;;
    esac ;;
  recommends)
    case $part-$format in
      kde-deb) echo qml6-module-org-kde-desktop ;;
      kde-rpm) echo kf6-qqc2-desktop-style ;;
      kde-arch) echo qqc2-desktop-style ;;
      gnome-deb | gnome-rpm | gnome-arch | helper-deb | helper-rpm | helper-arch | common-deb | common-rpm | common-arch) ;;
      *) usage ;;
    esac ;;
esac
