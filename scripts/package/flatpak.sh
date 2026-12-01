#!/bin/sh
# Builds the Flatpak on the KDE runtime (packaging/flatpak/) into build/repo.
#   sh scripts/package/flatpak.sh             build, install user-level and run it
#   sh scripts/package/flatpak.sh --no-run    build and install
#   sh scripts/package/flatpak.sh --bundle    build and write dist/<name>-<version>-<arch>.flatpak (no install)
# On the host it uses the Flathub org.flatpak.Builder app; CI sets FLATPAK_BUILDER=flatpak-builder, since that app reaches
# flatpak through a portal a container lacks. FLATPAK_STATE moves the builder's cache (default ~/.cache/<name>/flatpak-builder).
set -eu
cd "$(dirname "$0")/../.."
. packaging/package.env
state=${FLATPAK_STATE:-${XDG_CACHE_HOME:-$HOME/.cache}/$NAME/flatpak-builder}
version=$(sh scripts/release/version.sh)
rm -rf build/flatpak-input && mkdir -p build/flatpak-input "$state"
sh scripts/package/metainfo.sh > "build/flatpak-input/$APP_ID.metainfo.xml"
echo "$version" > build/flatpak-input/version
install=--install
[ "${1:-}" = --bundle ] && install=
${FLATPAK_BUILDER:-flatpak run --user org.flatpak.Builder} --user --install-deps-from=flathub --force-clean $install \
  --repo=build/repo --state-dir="$state" build/flatpak-app "packaging/flatpak/$APP_ID.yml"
case ${1:-} in
  --bundle)
    mkdir -p dist
    flatpak build-bundle --runtime-repo=https://dl.flathub.org/repo/flathub.flatpakrepo build/repo \
      "dist/$NAME-$version-$(uname -m).flatpak" "$APP_ID" ;;
  --no-run) ;;
  *) flatpak run --user "$APP_ID" ;;
esac
