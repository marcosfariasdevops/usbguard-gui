#!/bin/sh
# Writes the CycloneDX SBOMs of the two programs a release ships (the app and the root helper) into a directory, named after the
# version like the packages: usbguard-gui-<version>.cdx.json and usbguard-gui-helper-<version>.cdx.json. cargo cyclonedx
# (installed in the CI image) lists the crates of Cargo.lock each one builds from. Run from the repository root.
# sh scripts/release/sbom.sh <version> <out-dir>
set -eu
version=$1 out=$2
mkdir -p "$out"
# why: cargo cyclonedx writes one bom.json beside each crate's Cargo.toml; they are moved out so the tree stays clean
cleanup() { rm -f crates/*/bom.json; }
trap cleanup EXIT
cleanup
cargo cyclonedx --format json --spec-version 1.5 --override-filename bom
for crate in app helper; do
  name=usbguard-gui
  [ "$crate" = app ] || name=usbguard-gui-$crate
  [ -s "crates/$crate/bom.json" ] || { echo "cargo cyclonedx wrote no crates/$crate/bom.json" >&2; exit 1; }
  mv "crates/$crate/bom.json" "$out/$name-$version.cdx.json"
  echo "$out/$name-$version.cdx.json"
done
