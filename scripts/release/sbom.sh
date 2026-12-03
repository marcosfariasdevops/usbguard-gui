#!/bin/sh
# Writes the CycloneDX SBOMs of the programs a release ships (each frontend .standard.toml lists, and the root helper) into a
# directory, named like their packages and after the version: usbguard-gui-kde-<version>.cdx.json and
# usbguard-gui-helper-<version>.cdx.json. cargo cyclonedx (installed in the CI image) lists the crates of Cargo.lock each one builds
# from. Run from the repository root.
# sh scripts/release/sbom.sh <version> <out-dir>
set -eu
version=$1 out=$2
. "$(dirname "$0")/../../packaging/package.env"
FRONTENDS=$(sh "$(dirname "$0")/../frontends.sh")
mkdir -p "$out"
# why: cargo cyclonedx writes one bom.json beside each crate's Cargo.toml; they are moved out so the tree stays clean
cleanup() { rm -f crates/*/bom.json; }
trap cleanup EXIT
cleanup
cargo cyclonedx --format json --override-filename bom
for part in $FRONTENDS helper; do
  crate=frontend-$part
  [ "$part" != helper ] || crate=helper
  [ -s "crates/$crate/bom.json" ] || { echo "cargo cyclonedx wrote no crates/$crate/bom.json" >&2; exit 1; }
  mv "crates/$crate/bom.json" "$out/$NAME-$part-$version.cdx.json"
  echo "$out/$NAME-$part-$version.cdx.json"
done
