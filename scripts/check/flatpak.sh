#!/bin/sh
# The Flatpak's checks that need no build: cargo-sources.json is what Cargo.lock yields, and each frontend's manifest
# (each packaged one, scripts/frontends.sh --packaged) passes flatpak-builder-lint and its metainfo (with its releases) validates. Needs outbound
# access to Flathub, since flatpak-builder-lint manifest fetches its summary; it fails under --network=none. The metainfo's URLs are not fetched:
# the public home is not up yet (docs/adr/0003-packaging-and-releases.md). The build-time lints are in the same ADR.
set -eu
cd "$(dirname "$0")/../.."
. packaging/package.env
FRONTENDS=$(sh scripts/frontends.sh --packaged)
sh scripts/package/cargo-sources.sh --check
tmp=$(mktemp)
trap 'rm -f "$tmp"' EXIT
for frontend in $FRONTENDS; do
  . scripts/package/frontend.sh
  flatpak-builder-lint manifest "packaging/flatpak/$APP_ID.yml"
  sh scripts/package/metainfo.sh "$frontend" > "$tmp"
  appstreamcli validate --no-net "$tmp"
done
