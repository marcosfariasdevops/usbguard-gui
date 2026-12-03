#!/bin/sh
# Compiles the one catalog of the shared crates (ADR 0026), po/<lang>.po, into <localedir>/<lang>/LC_MESSAGES/<domain>.mo, the
# layout core's catalog reader searches (crates/core/src/text/locale.rs); the domain is NAME of packaging/package.env. A tree
# with no translation yet writes nothing. For the usbguard-gui-common package (scripts/package/stage.sh, /usr/share/locale) and
# each Flatpak, which bundles its own copy (/app/share/locale).
# sh scripts/package/catalog.sh <localedir>
set -eu
dir=$1
cd "$(dirname "$0")/../.."
. packaging/package.env
for po in po/*.po; do
  [ -e "$po" ] || continue
  lang=$(basename "$po" .po)
  mkdir -p "$dir/$lang/LC_MESSAGES"
  msgfmt --check -o "$dir/$lang/LC_MESSAGES/$NAME.mo" "$po"
  echo "$dir/$lang/LC_MESSAGES/$NAME.mo"
done
