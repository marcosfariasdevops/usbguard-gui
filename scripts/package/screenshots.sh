#!/bin/sh
# Takes the screenshots of the metainfo and the README (packaging/screenshots/) from a frontend's app in the dev box: builds
# it, runs it on a virtual X display against scripts/package/fake-usbguard.py on a private bus, and grabs the devices, rules
# and settings pages: the KDE app (the default) in Breeze Dark as devices.png, rules.png and settings.png, the GNOME app in
# Adwaita's dark style as gnome-devices.png, gnome-rules.png and gnome-settings.png.
#   sh scripts/dev/box sh scripts/package/screenshots.sh [kde|gnome]
# SCREENSHOTS_DIR writes them elsewhere; with LC_ALL, LANG and USBGUARD_GUI_LOCALEDIR (a catalog built by scripts/package/catalog.sh)
# they show a translation, for a look at it (the committed screenshots are English).
# For a local comparison set SCREENSHOTS_STYLE=org.kde.union, SCREENSHOTS_DIR to a separate folder, and install Union in the box.
# Set SCREENSHOTS_COLOR_SCHEME=light (default: dark) and a separate output directory for light comparison captures.
# SCREENSHOTS_PROFILE=debug reuses the CI debug build; SCREENSHOTS_STRICT=1 fails on Qt runtime warnings and critical messages.
# The stylesheet can move sidebar items, so inspect the resulting page titles before using comparison captures.
set -eu
cd "$(dirname "$0")/../.."
# why: the whole run sits in a session bus of its own, which dies with it; the app and the tools below use that one
[ -n "${SCREENSHOTS_BUS:-}" ] || exec dbus-run-session -- env SCREENSHOTS_BUS=1 sh "$0" "$@"
frontend=${1:-kde}
case $frontend in kde | gnome) ;; *) echo "usage: sh scripts/package/screenshots.sh [kde|gnome]" >&2; exit 2 ;; esac
if [ "$frontend" = kde ]; then
  case ${SCREENSHOTS_COLOR_SCHEME:-dark} in
    dark) scheme=BreezeDark ;;
    light) scheme=BreezeLight ;;
    *) echo "SCREENSHOTS_COLOR_SCHEME must be dark or light" >&2; exit 2 ;;
  esac
fi
if [ "$frontend" = kde ] && { [ "${SCREENSHOTS_STYLE:-org.kde.desktop}" != org.kde.desktop ] || [ "$scheme" != BreezeDark ]; }; then
  default_shots=$(realpath -m "$PWD/packaging/screenshots")
  comparison_shots=$(realpath -m "${SCREENSHOTS_DIR:-$default_shots}")
  case $comparison_shots in
    "$default_shots" | "$default_shots"/*)
      echo "Set SCREENSHOTS_DIR outside packaging/screenshots for comparison captures" >&2
      exit 2 ;;
  esac
fi
work=$(mktemp -d)
trap 'kill $(jobs -p) 2>/dev/null || true; rm -rf "$work"' EXIT
profile=${SCREENSHOTS_PROFILE:-release}
case $profile in
  release) cargo build --release --locked -p "usbguard-gui-$frontend" ;;
  debug) cargo build --locked -p "usbguard-gui-$frontend" ;;
  *) echo "SCREENSHOTS_PROFILE must be release or debug" >&2; exit 2 ;;
esac
app=$PWD/${CARGO_TARGET_DIR:-target}/$profile/usbguard-gui-$frontend
case ${CARGO_TARGET_DIR:-} in /*) app=$CARGO_TARGET_DIR/$profile/usbguard-gui-$frontend ;; esac
shots=${SCREENSHOTS_DIR:-$PWD/packaging/screenshots}
mkdir -p "$shots" "$work/state" "$work/run" && chmod 700 "$work/run"
export HOME="$work" XDG_STATE_HOME="$work/state" XDG_RUNTIME_DIR="$work/run"
export XDG_DATA_HOME="$work/data" XDG_CONFIG_HOME="$work/.config" XDG_CACHE_HOME="$work/cache"
# why: the screenshots show Breeze Dark; the KDE platform theme reads the scheme's colours from kdeglobals
mkdir -p "$work/.config" && cp "/usr/share/color-schemes/${scheme:-BreezeDark}.colors" "$work/.config/kdeglobals"
export QT_QPA_PLATFORMTHEME=kde
# why: a session-type bus on a socket of its own stands in for the system bus, so no real device shows up
dbus-daemon --config-file=/usr/share/dbus-1/session.conf --address="unix:path=$work/system" --nofork &
while [ ! -S "$work/system" ]; do sleep 0.1; done
export DBUS_SYSTEM_BUS_ADDRESS="unix:path=$work/system"
python3 scripts/package/fake-usbguard.py &
# why: -displayfd lets the server pick a free display and report it
Xvfb -displayfd 3 -nolisten tcp -nolisten local -screen 0 1100x740x24 3>"$work/display" >/dev/null 2>&1 &
while [ ! -s "$work/display" ]; do sleep 0.1; done
DISPLAY=:$(cat "$work/display")
export DISPLAY
if [ "$frontend" = gnome ]; then
  # why: GTK draws with cairo on a server without GL, in Adwaita's dark style, at the size of the KDE screenshots
  export GDK_BACKEND=x11 GSK_RENDERER=cairo ADW_DEBUG_COLOR_SCHEME=prefer-dark
  "$app" >/dev/null 2>&1 &
  xdotool search --sync --onlyvisible --class usbguard >/dev/null
  window=$(xdotool search --onlyvisible --class usbguard | head -n 1)
  xdotool windowsize "$window" 900 612 windowmove "$window" 0 0
  shot() { sleep 3; import -window root -crop 900x612+0+0 +repage "$shots/gnome-$1.png"; }
  shot devices
  # why: the sidebar's rows sit at fixed places in a window of this size, Rules the second; Settings opens with its shortcut
  xdotool mousemove 90 104 click 1
  shot rules
  xdotool key ctrl+comma
  shot settings
  exit 0
fi
export DISPLAY QT_QPA_PLATFORM=xcb QT_QUICK_CONTROLS_STYLE="${SCREENSHOTS_STYLE:-org.kde.desktop}"
if [ "${SCREENSHOTS_STRICT:-0}" = 1 ]; then
  # The Xvfb run stands in for an X11 Plasma desktop, including Union's platform integration.
  export XDG_CURRENT_DESKTOP=KDE XDG_SESSION_DESKTOP=KDE XDG_SESSION_TYPE=x11 KDE_FULL_SESSION=true DESKTOP_SESSION=plasma
  # The session bus was started before Xvfb and the disposable HOME were configured.
  # Give D-Bus activated portal services the same isolated display, filesystem and buses.
  mkdir -p "$XDG_DATA_HOME/applications" "$XDG_DATA_HOME/icons/hicolor/scalable/apps" "$XDG_CONFIG_HOME/xdg-desktop-portal"
  cp packaging/dev.marcosfarias.UsbguardGui.Kde.desktop "$XDG_DATA_HOME/applications/"
  cp packaging/dev.marcosfarias.UsbguardGui.Kde.svg "$XDG_DATA_HOME/icons/hicolor/scalable/apps/"
  # GDesktopAppInfo rejects entries whose Exec program is not resolvable on PATH.
  app_dir=$(dirname "$app")
  PATH="$app_dir:$PATH"
  export PATH
  python3 -c 'from gi.repository import Gio; assert Gio.DesktopAppInfo.new("dev.marcosfarias.UsbguardGui.Kde.desktop") is not None'
  printf '[preferred]\ndefault=kde;gtk;\n' > "$XDG_CONFIG_HOME/xdg-desktop-portal/kde-portals.conf"
  dbus-update-activation-environment DISPLAY HOME PATH XDG_RUNTIME_DIR XDG_DATA_HOME XDG_CONFIG_HOME XDG_CACHE_HOME \
    XDG_STATE_HOME XDG_CURRENT_DESKTOP XDG_SESSION_DESKTOP XDG_SESSION_TYPE KDE_FULL_SESSION DESKTOP_SESSION DBUS_SYSTEM_BUS_ADDRESS
  # Activate and verify the host portal before starting Qt. No real user session is involved.
  timeout 30s dbus-send --session --print-reply --dest=org.freedesktop.portal.Desktop \
    /org/freedesktop/portal/desktop org.freedesktop.DBus.Peer.Ping >/dev/null
  # A disposable draft, never saved/applied to the fake system or to a user's policy.
  mkdir -p "$XDG_DATA_HOME/usbguard-gui-kde/presets"
  printf 'version = 1\nname = "Fixture"\nrules = "allow id 1d6b:0002"\n' > "$XDG_DATA_HOME/usbguard-gui-kde/presets/fixture.toml"
  # Qt warnings and criticals terminate the test app, except for one stock distro bug whose exact blocks are checked below.
  # User-approved temporary exception: KDE Kirigami e2260c54b5732a2d724a2f6bd193025360376c93 fixes PageRow gradient spam.
  # Only the affected Breeze style and exact Fedora package build qualify; automatic expiry on any package update.
  known_breeze=0
  if [ "${SCREENSHOTS_ALLOW_KIRIGAMI_633:-0}" = 1 ] && [ "$QT_QUICK_CONTROLS_STYLE" = org.kde.desktop ] &&
    command -v rpm >/dev/null &&
    [ "$(rpm -q --qf '%{NAME}-%{EPOCHNUM}:%{VERSION}-%{RELEASE}.%{ARCH}' kf6-kirigami)" = kf6-kirigami-0:6.33.0-2.fc45.x86_64 ]; then
    known_breeze=1
    unset QT_FATAL_WARNINGS
    echo "Temporary stock Breeze exception: kf6-kirigami-0:6.33.0-2.fc45.x86_64 (upstream e2260c54); all other warnings fail"
  else
    export QT_FATAL_WARNINGS=1
  fi
  export QT_FATAL_CRITICALS=1
  # Use stderr even on a system with a journal, and make the severity explicit so any diagnostic is also checked in the log.
  export QT_FORCE_STDERR_LOGGING=1
  export QT_MESSAGE_PATTERN='qt:%{type}: %{message}' QT_LOGGING_RULES='*.warning=true;*.critical=true'
fi
USBGUARD_GUI_REPORT_STYLE=1 "$app" >"$work/kde.log" 2>&1 &
app_pid=$!
check_qt_log() {
  if [ "${known_breeze:-0}" = 1 ]; then
    python3 scripts/check/qt-runtime-log.py --allow-known-breeze "$@" "$work/kde.log"
  else
    python3 scripts/check/qt-runtime-log.py "$@" "$work/kde.log"
  fi
}
check_kde() {
  if ! kill -0 "$app_pid" 2>/dev/null || ! xdotool search --onlyvisible --class usbguard >/dev/null; then
    cat "$work/kde.log" >&2
    echo "The KDE app stopped before completing the comparison" >&2
    exit 1
  fi
  if [ "${SCREENSHOTS_STRICT:-0}" = 1 ] && ! check_qt_log; then
    cat "$work/kde.log" >&2
    echo "Qt runtime warning or critical message" >&2
    exit 1
  fi
}
if ! timeout 30s xdotool search --sync --onlyvisible --class usbguard >/dev/null; then
  cat "$work/kde.log" >&2
  echo "The KDE window did not open" >&2
  exit 1
fi
if [ -n "${SCREENSHOTS_STYLE:-}" ]; then
  # why: X may see the window just before the application finishes its QML load and reports the resolved style
  attempts=0
  while ! grep -Fq 'usbguard-gui: QtQuick Controls style:' "$work/kde.log" && [ "$attempts" -lt 50 ]; do
    sleep 0.1
    attempts=$((attempts + 1))
  done
  if ! grep -Fxq "usbguard-gui: QtQuick Controls style: $QT_QUICK_CONTROLS_STYLE" "$work/kde.log"; then
    cat "$work/kde.log" >&2
    echo "Could not prove the requested style was loaded; no comparison captures were taken" >&2
    exit 1
  fi
  grep -Fx "usbguard-gui: QtQuick Controls style: $QT_QUICK_CONTROLS_STYLE" "$work/kde.log"
fi
# why: the app lists the devices once it has connected, and the page repaints after a click; nothing signals either,
# so each grab waits a moment
shot() {
  sleep 3
  [ "${SCREENSHOTS_STRICT:-0}" != 1 ] || echo "Checking page: $1"
  check_kde
  import -window root -crop 900x612+0+0 +repage "$shots/$1.png"
}
shot devices
# why: the window is 900x612 at the display's corner and nothing decorates it, so the Rules and Settings entries of the
# sidebar sit at fixed coordinates; they move when the layout does
xdotool mousemove 60 89 click 1
shot rules
xdotool mousemove 60 561 click 1
shot settings
check_kde
if [ "${SCREENSHOTS_STRICT:-0}" = 1 ]; then
  # Repeated navigation exercises creation, removal and re-creation of the same pages.
  xdotool mousemove 60 52 click 1
  shot devices-reopened
  xdotool mousemove 60 89 click 1
  shot rules-reopened
  xdotool mousemove 60 126 click 1
  shot presets
  if ! python3 scripts/package/kde-navigation.py "$shots"; then
    cat "$work/kde.log" >&2
    exit 1
  fi
  check_kde
  xdotool mousemove 60 561 click 1
  shot settings-reopened
  xdotool mousemove 60 52 click 1
  shot devices-returned
  check_kde
  # Report exact known-event counts and fail on every unexpected diagnostic.
  if ! check_qt_log --report; then
    cat "$work/kde.log" >&2
    echo "Qt runtime warning or critical message" >&2
    exit 1
  fi
fi
