#!/bin/sh
# Inside a container of the target distro: installs the newest package of the app from <dir> with the distro's
# installer (which pulls the declared dependencies) and starts the app offscreen for a few seconds. Fails when the
# install fails, the app exits early, or it reports a missing QML module or library (an undeclared dependency).
# sh scripts/package/try.sh <dir>
set -eu
dir=$1
cd "$(dirname "$0")/../.."
. packaging/package.env
app=$NAME
case $(sh scripts/package/family.sh) in
  deb)
    apt-get update -qq
    DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends \
      "$(ls "$dir/$app"_*_"$(dpkg --print-architecture)".deb | tail -n 1)" >/dev/null ;;
  rpm) dnf install -y -q --setopt=install_weak_deps=False "$(ls "$dir/$app"-*."$(uname -m)".rpm | tail -n 1)" ;;
  arch) pacman -Syu --noconfirm >/dev/null && pacman -U --noconfirm "$(ls "$dir/$app"-*-"$(uname -m)".pkg.tar.* | tail -n 1)" ;;
esac
log=$(mktemp)
code=0
QT_QPA_PLATFORM=offscreen timeout 10 "$app" > "$log" 2>&1 || code=$?
cat "$log"
if grep -Eq 'is not installed|failed to load|Cannot load library|error while loading shared libraries' "$log"; then
  echo "the app is missing a runtime dependency" >&2
  exit 1
fi
[ "$code" = 124 ] || { echo "the app exited with $code before the timeout" >&2; exit 1; }
echo "the app starts"
