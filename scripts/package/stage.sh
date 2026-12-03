#!/bin/sh
# Builds the app in release mode and installs it under a staging root as a package lays it out: /usr/bin, the desktop
# file, the AppStream metainfo (with a <release> per tag) and the icon, and the helper (/usr/libexec) with its system bus,
# systemd and polkit files (docs/adr/0007-protect-helper.md). APP_VERSION is the version the app reports.
# sh scripts/package/stage.sh <destdir>
set -eu
dest=$1
cd "$(dirname "$0")/../.."
. packaging/package.env
# why: one cargo invocation unifies the features of what it builds, so the helper built beside the app would get core's
# catalog reader, which it leaves out (crates/helper/Cargo.toml); scripts/check/boundary.sh holds it out
cargo build --release --locked -p "$NAME"
cargo build --release --locked -p "$NAME-helper"
install -Dm755 "${CARGO_TARGET_DIR:-target}/release/$NAME" "$dest/usr/bin/$NAME"
install -Dm755 "${CARGO_TARGET_DIR:-target}/release/$NAME-helper" "$dest/usr/libexec/$NAME-helper"
install -Dm644 "packaging/helper/$SHARED_ID.Helper1.service" "$dest/usr/share/dbus-1/system-services/$SHARED_ID.Helper1.service"
install -Dm644 "packaging/helper/$SHARED_ID.Helper1.conf" "$dest/usr/share/dbus-1/system.d/$SHARED_ID.Helper1.conf"
install -Dm644 "packaging/helper/$SHARED_ID.policy" "$dest/usr/share/polkit-1/actions/$SHARED_ID.policy"
install -Dm644 "packaging/helper/$NAME-helper.service" "$dest/usr/lib/systemd/system/$NAME-helper.service"
install -Dm644 "packaging/helper/$NAME-end-paused.service" "$dest/usr/lib/systemd/system/$NAME-end-paused.service"
install -Dm644 "packaging/$APP_ID.desktop" "$dest/usr/share/applications/$APP_ID.desktop"
install -Dm644 "packaging/$APP_ID.svg" "$dest/usr/share/icons/hicolor/scalable/apps/$APP_ID.svg"
mkdir -p "$dest/usr/share/metainfo"
sh scripts/package/metainfo.sh > "$dest/usr/share/metainfo/$APP_ID.metainfo.xml"
