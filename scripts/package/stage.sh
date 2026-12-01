#!/bin/sh
# Builds the app in release mode and installs it under a staging root as a package lays it out: /usr/bin, the desktop
# file, the AppStream metainfo (with a <release> per tag) and the icon. APP_VERSION is the version the app reports.
# sh scripts/package/stage.sh <destdir>
set -eu
dest=$1
cd "$(dirname "$0")/../.."
. packaging/package.env
cargo build --release --locked -p "$NAME"
install -Dm755 "${CARGO_TARGET_DIR:-target}/release/$NAME" "$dest/usr/bin/$NAME"
install -Dm644 "packaging/$APP_ID.desktop" "$dest/usr/share/applications/$APP_ID.desktop"
install -Dm644 "packaging/$APP_ID.svg" "$dest/usr/share/icons/hicolor/scalable/apps/$APP_ID.svg"
mkdir -p "$dest/usr/share/metainfo"
sh scripts/package/metainfo.sh > "$dest/usr/share/metainfo/$APP_ID.metainfo.xml"
