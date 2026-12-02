#!/bin/sh
# Takes the screenshots of the metainfo (packaging/screenshots/) from the app in the dev box: builds it, runs it on a
# virtual X display against scripts/package/fake-usbguard.py on a private bus, and grabs the devices and rules pages.
#   sh scripts/dev/box sh scripts/package/screenshots.sh
set -eu
cd "$(dirname "$0")/../.."
work=$(mktemp -d)
trap 'kill $(jobs -p) 2>/dev/null || true; rm -rf "$work"' EXIT
cargo build --release --locked -p usbguard-gui
app=${CARGO_TARGET_DIR:-target}/release/usbguard-gui
export HOME=$work XDG_STATE_HOME=$work/state XDG_RUNTIME_DIR=$work/run
mkdir -p "$XDG_STATE_HOME" "$XDG_RUNTIME_DIR" && chmod 700 "$XDG_RUNTIME_DIR"
# why: a session-type bus on a socket of its own stands in for the system bus, so no real device shows up
dbus-daemon --config-file=/usr/share/dbus-1/session.conf --address="unix:path=$work/system" --fork
export DBUS_SYSTEM_BUS_ADDRESS="unix:path=$work/system"
python3 scripts/package/fake-usbguard.py &
Xvfb :99 -screen 0 1100x740x24 >/dev/null 2>&1 &
sleep 2
export DISPLAY=:99 QT_QPA_PLATFORM=xcb QT_QUICK_CONTROLS_STYLE=org.kde.desktop
mkdir -p packaging/screenshots
# why: the window is 900x612 at the display's corner and nothing decorates it; the drawer's entries sit at fixed heights
dbus-run-session -- sh -c '
  '"$app"' >/dev/null 2>&1 &
  sleep 8
  shot() { sleep 2; import -window root -crop 900x612+0+0 +repage "packaging/screenshots/$1.png"; }
  shot devices
  xdotool mousemove 20 22 click 1; sleep 2; xdotool mousemove 60 89 click 1; shot rules
  kill %1'
