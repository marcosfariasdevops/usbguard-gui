#!/bin/sh
# Inside a container of the target distro: installs the newest package of the app from <dir> with the distro's
# installer (which pulls the declared dependencies) and starts the app offscreen, as an unprivileged user, for a few seconds.
# Fails when the install fails, it leaves / without mode 755, the app exits early, or it reports a missing QML module or
# library (an undeclared dependency).
# sh scripts/package/try.sh <dir>
set -eu
# why: apt reads a relative dist/x.deb as a package name with a /release, so the directory goes absolute
dir=$(cd "$1" && pwd)
cd "$(dirname "$0")/../.."
. packaging/package.env
app=$NAME
case $(sh scripts/package/family.sh) in
  deb)
    apt-get update -qq
    distro=$(. /etc/os-release && echo "$ID$VERSION_ID")
    DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends \
      "$(sh scripts/package/newest.sh "$dir/$app"_*_"$distro"_"$(dpkg --print-architecture)".deb)" >/dev/null ;;
  rpm) dnf install -y -q --setopt=install_weak_deps=False "$(sh scripts/package/newest.sh "$dir/$app"-*."$(uname -m)".rpm)" ;;
  # why: a mirror that stalls for 10 s otherwise aborts the whole transaction
  arch) pacman -Syu --noconfirm --disable-download-timeout >/dev/null && pacman -U --noconfirm --disable-download-timeout "$(sh scripts/package/newest.sh "$dir/$app"-*-"$(uname -m)".pkg.tar.*)" ;;
esac
# why: a package whose root directory is packed as 0700 would make / unreadable for every user where a tool applies the archive's modes
[ "$(stat -c %a /)" = 755 ] || { echo "/ has mode $(stat -c %a /) after the install, not 755" >&2; exit 1; }
# why: the app never runs as root, and root would hide a file the package leaves unreadable
id tester >/dev/null 2>&1 || useradd -m tester
log=$(mktemp)
code=0
(cd / && runuser -u tester -- env HOME=/home/tester QT_QPA_PLATFORM=offscreen timeout 10 "$app") > "$log" 2>&1 || code=$?
cat "$log"
if grep -Eq 'is not installed|failed to load|Cannot load library|error while loading shared libraries' "$log"; then
  echo "the app is missing a runtime dependency" >&2
  exit 1
fi
[ "$code" = 124 ] || { echo "the app exited with $code before the timeout" >&2; exit 1; }
echo "the app starts"
