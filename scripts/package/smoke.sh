#!/bin/sh
# On the host: installs the package run.sh wrote into a fresh container of the same distro and architecture and starts
# the app offscreen for a few seconds. Fails when the install fails, or when the app reports a missing QML module or
# library (a runtime dependency the package does not declare).
# sh scripts/package/smoke.sh <target> [arch]
set -eu
cd "$(dirname "$0")/../.."
. packaging/package.env
target=${1:?usage: sh scripts/package/smoke.sh <target> [arch]}
arch=${2:-$(uname -m)}
image=$(sh scripts/package/image.sh "$target" "$arch")
podman run --rm --platform "$(sh scripts/package/image.sh --platform "$arch")" -v "$PWD/dist:/dist:ro,z" \
  -e PKG="$NAME" -e ARCH="$arch" "$image" sh -euc '
    . /etc/os-release
    case "$ID ${ID_LIKE:-}" in
      *debian* | *ubuntu*)
        deb=$(ls /dist/"$PKG"_*_"$(dpkg --print-architecture)".deb | tail -n 1)
        apt-get update -qq && DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends "$deb" ;;
      *fedora*) dnf install -y -q --setopt=install_weak_deps=False $(ls /dist/"$PKG"-*."$ARCH".rpm | tail -n 1) ;;
      *arch*) pacman -Syu --noconfirm && pacman -U --noconfirm $(ls /dist/"$PKG"-*-"$ARCH".pkg.tar.* | tail -n 1) ;;
    esac
    set +e
    QT_QPA_PLATFORM=offscreen timeout 10 "$PKG" > /tmp/log 2>&1
    code=$?
    set -e
    cat /tmp/log
    if grep -Eq "is not installed|failed to load|Cannot load library|error while loading shared libraries" /tmp/log; then exit 1; fi
    [ "$code" = 124 ] || { echo "the app exited with $code before the timeout"; exit 1; }
    echo "smoke test passed"
  '
