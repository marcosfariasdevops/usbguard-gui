#!/bin/sh
# Inside a container of the target distro: installs the newest package of the app from <dir> with the distro's
# installer (which pulls the declared dependencies) and starts the app offscreen, as an unprivileged user, for a few seconds.
# Fails when the install fails, a .deb packs its root directory as anything but 0755, the install changes the mode of /, the app
# exits early, or it reports a missing QML module or library (an undeclared dependency).
# sh scripts/package/try.sh <dir>
set -eu
# why: apt reads a relative dist/x.deb as a package name with a /release, so the directory goes absolute
dir=$(cd "$1" && pwd)
cd "$(dirname "$0")/../.."
. packaging/package.env
app=$NAME
# why: a container's / has whatever mode its image gives it (555 in Fedora's and Arch's), so the install is judged against that
root_mode=$(stat -c %a /)
case $(sh scripts/package/family.sh) in
  deb)
    apt-get update -qq
    pkg=$(sh scripts/package/newest.sh "$dir/$app"_*_"$(. /etc/os-release && echo "$ID$VERSION_ID")"_"$(dpkg --print-architecture)".deb)
    # why: a root directory packed as 0700 is / on a tool that applies the archive's modes (dpkg itself leaves an existing one alone)
    dpkg-deb -c "$pkg" | awk '$6 == "./" { found = 1; if ($1 != "drwxr-xr-x" || $2 != "root/root") bad = $1 " " $2 } END { exit !found || bad != "" }' || {
      echo "the package root ./ is not drwxr-xr-x root/root:" >&2
      dpkg-deb -c "$pkg" | awk '$6 == "./"' >&2
      exit 1
    }
    DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends "$pkg" >/dev/null ;;
  # why: Fedora ships the D-Bus bridge as its own package, which the RPM has to pull in (ADR 0004)
  rpm)
    dnf install -y -q --setopt=install_weak_deps=False "$(sh scripts/package/newest.sh "$dir/$app"-*."$(uname -m)".rpm)"
    rpm -q usbguard-dbus ;;
  # why: a mirror that stalls for 10 s otherwise aborts the whole transaction
  arch)
    pacman -Syu --noconfirm --disable-download-timeout >/dev/null
    pacman -U --noconfirm --disable-download-timeout "$(sh scripts/package/newest.sh "$dir/$app"-*-"$(uname -m)".pkg.tar.*)" ;;
esac
[ "$(stat -c %a /)" = "$root_mode" ] || { echo "the install changed the mode of / from $root_mode to $(stat -c %a /)" >&2; exit 1; }
# why: the app runs as a user below, which needs to read and cross /
perm=$(stat -c %A /)
case ${perm#???????} in r-x | rwx | r-t | rwt) ;; *) echo "/ ($perm) is not readable and searchable by every user" >&2; exit 1 ;; esac
# why: the app never runs as root, and root would hide a file the package leaves unreadable
id tester >/dev/null 2>&1 || useradd -m tester
log=$(mktemp)
code=0
# why: Fedora's base image has no runuser (util-linux has); a test tool, not a dependency of the app
command -v runuser >/dev/null || dnf install -y -q util-linux
# why: an app whose QML fails to load exits non-zero at once (it must not keep running windowless), which the check below
# reports as an early exit; the grep names the likely cause
(cd / && runuser -u tester -- env HOME=/home/tester QT_QPA_PLATFORM=offscreen timeout 10 "$app") > "$log" 2>&1 || code=$?
cat "$log"
if grep -Eq 'is not installed|failed to load|Cannot load library|error while loading shared libraries' "$log"; then
  echo "the app is missing a runtime dependency" >&2
  exit 1
fi
[ "$code" = 124 ] || { echo "the app exited with $code before the timeout" >&2; exit 1; }
echo "the app starts"
