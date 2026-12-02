#!/bin/sh
# The Flatpak's checks that need no build and no network: cargo-sources.json is what Cargo.lock yields, the manifest
# passes flatpak-builder-lint, and the metainfo (with its releases) validates. The URLs in it are not fetched: the public
# home is not up yet (docs/adr/0003-packaging-and-releases.md). The build-time lints are in the same ADR.
set -eu
cd "$(dirname "$0")/../.."
. packaging/package.env
sh scripts/package/cargo-sources.sh --check
flatpak-builder-lint manifest "packaging/flatpak/$APP_ID.yml"
tmp=$(mktemp)
trap 'rm -f "$tmp"' EXIT
sh scripts/package/metainfo.sh > "$tmp"
appstreamcli validate --no-net "$tmp"
