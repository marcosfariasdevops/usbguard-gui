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
# why: the build runs from a fixed directory, a copy of the tracked and new files: the cc crate names the objects of the bridge's C++ by a
# hash of the source's path, and their order in the library, so in the binary, follows from the names; a build from another directory
# (a checkout is wherever the job puts it) would link in another order
build=/usr/src/$NAME
rm -rf "$build" && mkdir -p "$build"
git -c safe.directory='*' ls-files -z --cached --others --exclude-standard | tar --exclude=third_party --ignore-failed-read --null -T - -cf - | tar -xf - -C "$build"
# why: cargo puts the C++ the bridge generates in its target directory, and the cc crate names (so orders) its objects by a hash of their
# directory: the target directory is reached through a fixed path, a link to wherever the job keeps it (cargo does not resolve the link)
ln -sfn "$(mkdir -p "${CARGO_TARGET_DIR:=$build/target}" && cd "$CARGO_TARGET_DIR" && pwd)" /usr/src/target
CARGO_TARGET_DIR=/usr/src/target
# why: rustc and the C compiler cc runs for a crate keep the paths they read from (panic messages, debug info, __FILE__), and the cargo and
# rustup homes are wherever the job puts them: a fixed prefix in their place keeps the binaries the same
RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/usr/src/cargo --remap-path-prefix=${RUSTUP_HOME:-$HOME/.rustup}=/usr/src/rustup"
CFLAGS="${CFLAGS:-} -ffile-prefix-map=${CARGO_HOME:-$HOME/.cargo}=/usr/src/cargo"
CXXFLAGS="${CXXFLAGS:-} -ffile-prefix-map=${CARGO_HOME:-$HOME/.cargo}=/usr/src/cargo"
# why: rcc embeds each resource's modification time unless SOURCE_DATE_EPOCH is set, and cxx-qt runs it with an empty environment. QMAKE
# points cxx-qt at a qmake whose libexec directory holds Qt's tools as they are and an rcc that sets the variable first. Only a frontend
# built with Qt has one: the build of another (GNOME) has no Qt installed
real=$(command -v qmake6 || command -v qmake || true)
if [ -n "$real" ]; then
  qt=/usr/src/qt-tools
  libexec=$("$real" -query QT_HOST_LIBEXECS/get)
  rm -rf "$qt" && mkdir -p "$qt/libexec"
  for f in "$libexec"/*; do ln -s "$f" "$qt/libexec/"; done
  rm "$qt/libexec/rcc"
  printf '#!/bin/sh\nSOURCE_DATE_EPOCH=%s exec %s "$@"\n' "${SOURCE_DATE_EPOCH:-$(sh scripts/package/epoch.sh)}" "$libexec/rcc" > "$qt/libexec/rcc"
  printf '#!/bin/sh\ncase "$*" in "-query QT_HOST_LIBEXECS"*) echo %s ;; *) exec %s "$@" ;; esac\n' "$qt/libexec" "$real" > "$qt/qmake"
  chmod 755 "$qt/qmake" "$qt/libexec/rcc"
  QMAKE=$qt/qmake
  export QMAKE
fi
export RUSTFLAGS CFLAGS CXXFLAGS CARGO_TARGET_DIR
(
  cd "$build"
  # why: a build names its packages (ADR 0024), so a distro build of one frontend never needs another toolkit. One cargo invocation
  # also unifies the features of what it builds, so the helper built beside the app would get core's catalog reader, which it
  # leaves out (crates/helper/Cargo.toml); scripts/check/boundary.sh holds it out
  cargo build --release --locked -p "$PACKAGE"
  cargo build --release --locked -p "$NAME-helper"
)
target=$CARGO_TARGET_DIR/release
mkdir -p "$app" "$helper" "$common/usr/share/locale"
install -Dm755 "$target/$PACKAGE" "$app/usr/bin/$PACKAGE"
# the desktop file with its actions named in the catalog's languages (ADR 0033)
mkdir -p "$app/usr/share/applications"
sh scripts/package/desktop.sh "$FRONTEND" > "$app/usr/share/applications/$APP_ID.desktop"
chmod 644 "$app/usr/share/applications/$APP_ID.desktop"
install -Dm644 "packaging/$APP_ID.svg" "$app/usr/share/icons/hicolor/scalable/apps/$APP_ID.svg"
# a symbolic icon, for a frontend whose desktop shows one (the GNOME HIG's)
if [ -f "packaging/$APP_ID-symbolic.svg" ]; then
  install -Dm644 "packaging/$APP_ID-symbolic.svg" "$app/usr/share/icons/hicolor/symbolic/apps/$APP_ID-symbolic.svg"
fi
mkdir -p "$app/usr/share/metainfo"
sh scripts/package/metainfo.sh "$FRONTEND" > "$app/usr/share/metainfo/$APP_ID.metainfo.xml"
install -Dm755 "$target/$NAME-helper" "$helper/usr/libexec/$NAME-helper"
install -Dm644 "packaging/helper/$SHARED_ID.Helper1.service" "$helper/usr/share/dbus-1/system-services/$SHARED_ID.Helper1.service"
install -Dm644 "packaging/helper/$SHARED_ID.Helper1.conf" "$helper/usr/share/dbus-1/system.d/$SHARED_ID.Helper1.conf"
install -Dm644 "packaging/helper/$SHARED_ID.policy" "$helper/usr/share/polkit-1/actions/$SHARED_ID.policy"
install -Dm644 "packaging/helper/$NAME-helper.service" "$helper/usr/lib/systemd/system/$NAME-helper.service"
install -Dm644 "packaging/helper/$NAME-end-paused.service" "$helper/usr/lib/systemd/system/$NAME-end-paused.service"
install -Dm644 "packaging/helper/$NAME-check-logout.service" "$helper/usr/lib/systemd/system/$NAME-check-logout.service"
sh scripts/package/catalog.sh "$common/usr/share/locale"
# why: the package always holds a file of its own: dpkg takes a package whose files are all directories others own as replaced, and
# removes it under the frontend that depends on it (while po/ holds no translation, the catalog is empty)
install -Dm644 LICENSE "$common/usr/share/licenses/$NAME-common/LICENSE"
