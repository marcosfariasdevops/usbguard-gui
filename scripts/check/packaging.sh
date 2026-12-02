#!/bin/sh
# The packaging files that need no build: the desktop file, the helper's systemd unit, polkit policy and D-Bus configuration and
# service file are well formed. The package itself is built and tried by the package jobs of .forgejo/workflows/ci.yml.
set -eu
cd "$(dirname "$0")/../.."
sh scripts/release/foreign-matrix.test.sh
desktop-file-validate packaging/*.desktop
xmllint --noout packaging/helper/*.policy packaging/helper/*.conf
# why: the unit's ExecStart is installed with the package, so verify reads a copy that points at a file that exists here
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
for unit in packaging/helper/*.service; do
  grep -q '^\[Unit\]' "$unit" || continue
  sed "s|^ExecStart=.*|ExecStart=/bin/true|" "$unit" > "$tmp/$(basename "$unit")"
  systemd-analyze verify "$tmp/$(basename "$unit")"
done
