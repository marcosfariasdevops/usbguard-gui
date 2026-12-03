#!/bin/sh
# Builds a frontend's Flatpak (default kde; its manifest is packaging/flatpak/<app id>.yml, on that frontend's runtime) into build/repo.
# It bundles its own copy of the catalog and no Helper: it uses the one a host's usbguard-gui-helper package installs (ADR 0024).
#   sh scripts/package/flatpak.sh [frontend]             build, install user-level and run it
#   sh scripts/package/flatpak.sh --no-run [frontend]    build and install
#   sh scripts/package/flatpak.sh --bundle [frontend]    build and write dist/<package>-<version>-<arch>.flatpak (no install)
# On the host it uses the Flathub org.flatpak.Builder app; CI sets FLATPAK_BUILDER=flatpak-builder, since that app reaches
# flatpak through a portal a container lacks. FLATPAK_STATE moves the builder's cache (default ~/.cache/<name>/flatpak-builder).
set -eu
mode=
case ${1:-} in --no-run | --bundle) mode=$1; shift ;; esac
frontend=${1:-}
cd "$(dirname "$0")/../.."
. packaging/package.env
. scripts/package/frontend.sh
state=${FLATPAK_STATE:-${XDG_CACHE_HOME:-$HOME/.cache}/$NAME/flatpak-builder}
version=$(sh scripts/release/version.sh)
rm -rf build/flatpak-input && mkdir -p build/flatpak-input "$state"
sh scripts/package/metainfo.sh "$FRONTEND" > "build/flatpak-input/$APP_ID.metainfo.xml"
echo "$version" > build/flatpak-input/version
install=--install
[ "$mode" = --bundle ] && install=
${FLATPAK_BUILDER:-flatpak run --user org.flatpak.Builder} --user --install-deps-from=flathub --force-clean $install \
  --repo=build/repo --state-dir="$state" build/flatpak-app "packaging/flatpak/$APP_ID.yml"
case $mode in
  --bundle)
    mkdir -p dist
    flatpak build-bundle --runtime-repo=https://dl.flathub.org/repo/flathub.flatpakrepo build/repo \
      "dist/$PACKAGE-$version-$(uname -m).flatpak" "$APP_ID" ;;
  --no-run) ;;
  *) flatpak run --user "$APP_ID" ;;
esac
