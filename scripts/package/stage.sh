#!/bin/sh
# Builds a frontend and the Helper in release mode and lays out one root per package under <destdir>, each as its package
# installs it (docs/adr/0024-frontend-boundary-and-identity.md):
#   <destdir>/usbguard-gui-<frontend>  /usr/bin/usbguard-gui-<frontend>, the desktop file, the AppStream metainfo (with a <release>
#                                      per tag) and the icon of that frontend
#   <destdir>/usbguard-gui-helper      the Helper (/usr/libexec) with its system bus, systemd and polkit files (docs/adr/0007-protect-helper.md)
#   <destdir>/usbguard-gui-common      the catalog under /usr/share/locale (scripts/package/catalog.sh) and its licence, no code
# The shared two are staged once, whichever frontend builds them. APP_VERSION is the version the app reports.
# sh scripts/package/stage.sh <destdir> [frontend]
set -eu
dest=$1 frontend=${2:-}
cd "$(dirname "$0")/../.."
. packaging/package.env
. scripts/package/frontend.sh
app=$dest/$PACKAGE helper=$dest/$NAME-helper common=$dest/$NAME-common
# why: a build names its packages (ADR 0024), so a distro build of one frontend never needs another toolkit. One cargo invocation
# also unifies the features of what it builds, so the helper built beside the app would get core's catalog reader, which it
# leaves out (crates/helper/Cargo.toml); scripts/check/boundary.sh holds it out
cargo build --release --locked -p "$PACKAGE"
cargo build --release --locked -p "$NAME-helper"
target=${CARGO_TARGET_DIR:-target}/release
mkdir -p "$app" "$helper" "$common/usr/share/locale"
install -Dm755 "$target/$PACKAGE" "$app/usr/bin/$PACKAGE"
install -Dm644 "packaging/$APP_ID.desktop" "$app/usr/share/applications/$APP_ID.desktop"
install -Dm644 "packaging/$APP_ID.svg" "$app/usr/share/icons/hicolor/scalable/apps/$APP_ID.svg"
mkdir -p "$app/usr/share/metainfo"
sh scripts/package/metainfo.sh "$FRONTEND" > "$app/usr/share/metainfo/$APP_ID.metainfo.xml"
install -Dm755 "$target/$NAME-helper" "$helper/usr/libexec/$NAME-helper"
install -Dm644 "packaging/helper/$SHARED_ID.Helper1.service" "$helper/usr/share/dbus-1/system-services/$SHARED_ID.Helper1.service"
install -Dm644 "packaging/helper/$SHARED_ID.Helper1.conf" "$helper/usr/share/dbus-1/system.d/$SHARED_ID.Helper1.conf"
install -Dm644 "packaging/helper/$SHARED_ID.policy" "$helper/usr/share/polkit-1/actions/$SHARED_ID.policy"
install -Dm644 "packaging/helper/$NAME-helper.service" "$helper/usr/lib/systemd/system/$NAME-helper.service"
install -Dm644 "packaging/helper/$NAME-end-paused.service" "$helper/usr/lib/systemd/system/$NAME-end-paused.service"
sh scripts/package/catalog.sh "$common/usr/share/locale"
# why: the package always holds a file of its own: dpkg takes a package whose files are all directories others own as replaced, and
# removes it under the frontend that depends on it (while po/ holds no translation, the catalog is empty)
install -Dm644 LICENSE "$common/usr/share/licenses/$NAME-common/LICENSE"
