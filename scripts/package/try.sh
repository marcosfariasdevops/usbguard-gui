#!/bin/sh
# Inside a container of the target distro: installs the newest packages of a frontend (default kde), usbguard-gui-helper and
# usbguard-gui-common from <dir> with the distro's installer (which pulls the declared dependencies) and starts the frontend
# offscreen, as an unprivileged user, for a few seconds. Fails when the install fails, a .deb packs its root directory as anything
# but 0755, the install leaves / unreadable or unsearchable for anyone, a file of the Helper is not owned by usbguard-gui-helper
# alone or one of the catalog by usbguard-gui-common alone (or the frontend's package holds either), the app exits early, or it
# reports a missing QML module or library (an undeclared dependency).
# sh scripts/package/try.sh <dir> [frontend]
set -eu
# why: apt reads a relative dist/x.deb as a package name with a /release, so the directory goes absolute
dir=$(cd "$1" && pwd) frontend=${2:-}
cd "$(dirname "$0")/../.."
. packaging/package.env
. scripts/package/frontend.sh
app=$PACKAGE helper=$NAME-helper common=$NAME-common
format=$(sh scripts/package/family.sh)
case $format in
  deb)
    apt-get update -qq
    # why: os-release is read in a shell of its own: its NAME would shadow package.env's
    distro=$(env -i sh -c ". /etc/os-release && echo \"\$ID\$VERSION_ID\"") arch=$(dpkg --print-architecture)
    pkgs="$(sh scripts/package/newest.sh "$dir/$app"_*_"${distro}_$arch".deb)
$(sh scripts/package/newest.sh "$dir/$helper"_*_"${distro}_$arch".deb)
$(sh scripts/package/newest.sh "$dir/$common"_*_"$distro"_all.deb)"
    # why: a root directory packed as 0700 is / on a tool that applies the archive's modes (dpkg itself leaves an existing one alone)
    for pkg in $pkgs; do
      dpkg-deb -c "$pkg" | awk '$6 == "./" { found = 1; if ($1 != "drwxr-xr-x" || $2 != "root/root") bad = $1 " " $2 } END { exit !found || bad != "" }' || {
        echo "the package root ./ of $pkg is not drwxr-xr-x root/root:" >&2
        dpkg-deb -c "$pkg" | awk '$6 == "./"' >&2
        exit 1
      }
    done
    # why: one path per line, split on purpose
    # shellcheck disable=SC2086
    DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends $pkgs >/dev/null ;;
  # why: Fedora ships the D-Bus bridge as its own package, which the RPM has to pull in (ADR 0004)
  rpm)
    # why: CI's package-try image (scripts/package/ci-image.sh) holds the declared runtime dependencies and records their list
    # (ADR 0027). The packages install from it with no repository enabled, so nothing is downloaded and a dependency outside that
    # list fails the install; an image built from another list is stale and would hide a change to it
    set --
    preinstalled=/usr/local/share/usbguard-gui/runtime-deps
    if [ -f "$preinstalled" ]; then
      [ "$(cat "$preinstalled")" = "$(sh scripts/package/deps.sh try rpm "$FRONTEND")" ] || {
        echo "the image's runtime dependencies are not scripts/package/deps.sh's: rebuild it (sh scripts/package/ci-image.sh $FRONTEND)" >&2
        exit 1
      }
      set -- --disablerepo='*'
    fi
    sh scripts/package/dnf.sh "$@" "$(sh scripts/package/newest.sh "$dir/$app"-[0-9]*."$(uname -m)".rpm)" \
      "$(sh scripts/package/newest.sh "$dir/$helper"-[0-9]*."$(uname -m)".rpm)" "$(sh scripts/package/newest.sh "$dir/$common"-[0-9]*.noarch.rpm)"
    rpm -q usbguard-dbus ;;
  # why: a mirror that stalls for 10 s otherwise aborts the whole transaction
  arch)
    pacman -Syu --noconfirm --disable-download-timeout >/dev/null
    pacman -U --noconfirm --disable-download-timeout "$(sh scripts/package/newest.sh "$dir/$app"-[0-9]*-"$(uname -m)".pkg.tar.*)" \
      "$(sh scripts/package/newest.sh "$dir/$helper"-[0-9]*-"$(uname -m)".pkg.tar.*)" "$(sh scripts/package/newest.sh "$dir/$common"-[0-9]*-any.pkg.tar.*)" ;;
esac
# why: the distro's filesystem package may set / to its own mode (555 in Fedora and Arch, where Docker starts the container at 755);
# what must not happen is a package taking read or search away from anyone, as a .deb root packed as 0700 would
mode=$(stat -c %a /)
[ $((0$mode & 0555)) = $((0555)) ] || { echo "the install left / as $mode, not readable and searchable by everyone" >&2; exit 1; }

# The shared files are owned once (ADR 0024): every file of the Helper's and the catalog's package by that package alone, and none
# of the frontend's in their places, so a second frontend installs beside this one.
listed() { # the paths a package lists
  case $format in
    deb) dpkg -L "$1" ;;
    rpm) rpm -ql "$1" ;;
    arch) pacman -Qlq "$1" ;;
  esac
}
# why: a container image may keep files out on purpose (Arch's NoExtract of usr/share/locale), so ownership is asked of what is there
files() { listed "$1" | while IFS= read -r f; do [ -f "$f" ] && [ ! -L "$f" ] && echo "$f"; done; }
owners() { # every package that owns a path, one per line
  case $format in
    deb) dpkg -S "$1" | sed 's/: .*//' | tr ',' '\n' | sed 's/^ *//' ;;
    rpm) rpm -qf --qf '%{NAME}\n' "$1" ;;
    arch) pacman -Qqo "$1" ;;
  esac | sort -u
}
for pkg in "$helper" "$common"; do
  for f in $(files "$pkg"); do
    [ "$(owners "$f")" = "$pkg" ] || { echo "$f is owned by $(owners "$f" | paste -sd' ' -), not by $pkg alone" >&2; exit 1; }
  done
done
for f in /usr/libexec/$helper /usr/lib/systemd/system/$helper.service /usr/lib/systemd/system/$NAME-end-paused.service /usr/lib/systemd/system/$NAME-check-logout.service \
  /usr/share/dbus-1/system-services/$SHARED_ID.Helper1.service /usr/share/polkit-1/actions/$SHARED_ID.policy; do
  [ "$(owners "$f")" = "$helper" ] || { echo "$f is not installed by $helper" >&2; exit 1; }
done
shared=$(files "$app" | grep -E '^/usr/(libexec|share/locale|share/dbus-1|share/polkit-1|lib/systemd)/' || true)
[ -z "$shared" ] || { echo "$app holds files of the Helper or the catalog:" >&2; echo "$shared" >&2; exit 1; }
catalog=$(listed "$common" | grep -c "/LC_MESSAGES/$NAME\.mo\$" || true)
echo "$helper owns the Helper's files, $common the catalog ($catalog languages)"

# why: the app runs as a user below, which needs to read and cross /
perm=$(stat -c %A /)
case ${perm#???????} in r-x | rwx | r-t | rwt) ;; *) echo "/ ($perm) is not readable and searchable by every user" >&2; exit 1 ;; esac
# why: the app never runs as root, and root would hide a file the package leaves unreadable
id tester >/dev/null 2>&1 || useradd -m tester
log=$(mktemp)
code=0
# why: Fedora's base image has no runuser (util-linux has); a test tool, not a dependency of the app
command -v runuser >/dev/null || sh scripts/package/dnf.sh util-linux
# why: an app whose QML fails to load exits non-zero at once (it must not keep running windowless), which the check below
# reports as an early exit; the grep names the likely cause
# why: Qt draws offscreen without a display server; GTK has no such platform, so a GTK frontend starts on a virtual X display, a
# test tool like runuser
display=QT_QPA_PLATFORM=offscreen
case $FRONTEND in
  kde) ;;
  *)
    if ! command -v Xvfb >/dev/null; then
      case $format in
        deb) DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends xvfb >/dev/null ;;
        rpm) sh scripts/package/dnf.sh xorg-x11-server-Xvfb ;;
        arch) pacman -S --noconfirm --needed --disable-download-timeout xorg-server-xvfb >/dev/null ;;
      esac
    fi
    xlog=$(mktemp)
    # why: the CI containers share the host's network namespace, where an abstract socket of another Xvfb on :99 would clash; the
    # socket file in this container's /tmp is enough
    Xvfb :99 -nolisten tcp -nolisten local >"$xlog" 2>&1 &
    xvfb=$!
    display="DISPLAY=:99 GDK_BACKEND=x11 GSK_RENDERER=cairo"
    # why: on a loaded host the server takes longer than a fixed second to listen; the app started before it fails to open the display
    tries=0
    until [ -S /tmp/.X11-unix/X99 ]; do
      tries=$((tries + 1))
      if ! kill -0 "$xvfb" 2>/dev/null; then
        cat "$xlog" >&2
        echo "Xvfb exited before it listened" >&2
        exit 1
      fi
      if [ "$tries" -gt 300 ]; then
        cat "$xlog" >&2
        echo "Xvfb did not listen within 30 s" >&2
        exit 1
      fi
      sleep 0.1
    done ;;
esac
# why: $display is one or more NAME=value words for env, split on purpose
# shellcheck disable=SC2086
(cd / && runuser -u tester -- env HOME=/home/tester $display timeout 10 "$app") > "$log" 2>&1 || code=$?
cat "$log"
if grep -Eq 'is not installed|failed to load|Cannot load library|error while loading shared libraries' "$log"; then
  echo "the app is missing a runtime dependency" >&2
  exit 1
fi
[ "$code" = 124 ] || { echo "the app exited with $code before the timeout" >&2; exit 1; }
echo "the app starts"
