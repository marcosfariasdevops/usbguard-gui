#!/bin/sh
# Writes packaging/flatpak/cargo-sources.json from Cargo.lock: every crate as a source of its own, so flatpak-builder
# fetches them before the build and cargo builds with --offline (Flathub builds without network). The generator is
# flatpak-cargo-generator, pinned in .forgejo/ci.Containerfile; run this in the dev box.
#   sh scripts/package/cargo-sources.sh           regenerate
#   sh scripts/package/cargo-sources.sh --check   fail while the file is not what Cargo.lock yields
set -eu
cd "$(dirname "$0")/../.."
out=packaging/flatpak/cargo-sources.json
if [ "${1:-}" = --check ]; then
  tmp=$(mktemp)
  trap 'rm -f "$tmp"' EXIT
  flatpak-cargo-generator Cargo.lock -o "$tmp"
  cmp -s "$tmp" "$out" || { echo "$out is stale: run sh scripts/package/cargo-sources.sh" >&2; exit 1; }
else
  flatpak-cargo-generator Cargo.lock -o "$out"
fi
