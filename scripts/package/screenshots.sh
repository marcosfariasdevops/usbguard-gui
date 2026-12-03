#!/bin/sh
# Takes the screenshots of the metainfo and the README (packaging/screenshots/) from the KDE app in the dev box: builds it,
# runs it in Breeze Dark on a virtual X display against scripts/package/fake-usbguard.py on a private bus, and grabs the
# devices, rules and settings pages.
#   sh scripts/dev/box sh scripts/package/screenshots.sh
# SCREENSHOTS_DIR writes them elsewhere; with LC_ALL, LANG and USBGUARD_GUI_LOCALEDIR (a catalog built by scripts/package/catalog.sh)
# they show a translation, for a look at it (the committed screenshots are English).
set -eu
cd "$(dirname "$0")/../.."
# why: the whole run sits in a session bus of its own, which dies with it; the app and the tools below use that one
[ -n "${SCREENSHOTS_BUS:-}" ] || exec dbus-run-session -- env SCREENSHOTS_BUS=1 sh "$0" "$@"
work=$(mktemp -d)
trap 'kill $(jobs -p) 2>/dev/null || true; rm -rf "$work"' EXIT
cargo build --release --locked -p usbguard-gui-kde
app=$PWD/${CARGO_TARGET_DIR:-target}/release/usbguard-gui-kde
case ${CARGO_TARGET_DIR:-} in /*) app=$CARGO_TARGET_DIR/release/usbguard-gui-kde ;; esac
shots=${SCREENSHOTS_DIR:-$PWD/packaging/screenshots}
mkdir -p "$shots" "$work/state" "$work/run" && chmod 700 "$work/run"
export HOME="$work" XDG_STATE_HOME="$work/state" XDG_RUNTIME_DIR="$work/run"
# why: the screenshots show Breeze Dark; the KDE platform theme reads the scheme's colours from kdeglobals
mkdir -p "$work/.config" && cp /usr/share/color-schemes/BreezeDark.colors "$work/.config/kdeglobals"
export QT_QPA_PLATFORMTHEME=kde
# why: a session-type bus on a socket of its own stands in for the system bus, so no real device shows up
dbus-daemon --config-file=/usr/share/dbus-1/session.conf --address="unix:path=$work/system" --nofork &
while [ ! -S "$work/system" ]; do sleep 0.1; done
export DBUS_SYSTEM_BUS_ADDRESS="unix:path=$work/system"
python3 scripts/package/fake-usbguard.py &
# why: -displayfd lets the server pick a free display and report it
Xvfb -displayfd 3 -screen 0 1100x740x24 3>"$work/display" >/dev/null 2>&1 &
while [ ! -s "$work/display" ]; do sleep 0.1; done
DISPLAY=:$(cat "$work/display")
export DISPLAY QT_QPA_PLATFORM=xcb QT_QUICK_CONTROLS_STYLE=org.kde.desktop
"$app" >/dev/null 2>&1 &
xdotool search --sync --onlyvisible --class usbguard >/dev/null
# why: the app lists the devices once it has connected, and the page repaints after a click; nothing signals either,
# so each grab waits a moment
shot() { sleep 3; import -window root -crop 900x612+0+0 +repage "$shots/$1.png"; }
shot devices
# why: the window is 900x612 at the display's corner and nothing decorates it, so the menu button and the Rules and Settings entries
# of the drawer sit at fixed coordinates; they move when the layout does
xdotool mousemove 20 22 click 1; sleep 2; xdotool mousemove 60 89 click 1
shot rules
xdotool mousemove 20 22 click 1; sleep 2; xdotool mousemove 60 371 click 1
shot settings
