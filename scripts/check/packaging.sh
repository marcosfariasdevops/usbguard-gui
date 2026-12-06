#!/bin/sh
# The packaging files that need no build: every packaged frontend's desktop file and metainfo (scripts/frontends.sh --packaged; each with
# its icon and Flatpak manifest), and the helper's systemd units, polkit policy and D-Bus configuration and service file are well formed (that the helper builds without core's catalog reader is scripts/check/boundary.sh's). The package itself is built and tried by the package jobs of .forgejo/workflows/ci.yml.
set -eu
cd "$(dirname "$0")/../.."
sh scripts/release/foreign-matrix.test.sh
. packaging/package.env
FRONTENDS=$(sh scripts/frontends.sh --packaged)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
for frontend in $FRONTENDS; do
  . scripts/package/frontend.sh
  [ -d "crates/frontend-$frontend" ] || { echo "packaging/package.env packages $frontend, which has no crates/frontend-$frontend" >&2; exit 1; }
  for f in "packaging/$APP_ID.svg" "packaging/flatpak/$APP_ID.yml"; do
    [ -f "$f" ] || { echo "the frontend $frontend has no $f" >&2; exit 1; }
  done
  desktop-file-validate "packaging/$APP_ID.desktop"
  # why: the file as the packages install it, with its actions named in the catalog's languages (ADR 0033)
  sh scripts/package/desktop.sh "$frontend" > "$tmp/$APP_ID.desktop"
  desktop-file-validate "$tmp/$APP_ID.desktop"
  grep -qx "Exec=$PACKAGE.*" "packaging/$APP_ID.desktop" || { echo "packaging/$APP_ID.desktop does not start $PACKAGE" >&2; exit 1; }
  # why: the metainfo with its releases, as stage.sh installs it; its URLs are not fetched (scripts/check/flatpak.sh says why)
  sh scripts/package/metainfo.sh "$frontend" > "$tmp/$APP_ID.metainfo.xml"
  appstreamcli validate --no-net "$tmp/$APP_ID.metainfo.xml"
done
xmllint --noout packaging/helper/*.policy packaging/helper/*.conf
# why: polkit's own DTD (package polkit, in the box image) says what an action may hold; a wrong element would be ignored at install
# why: the DOCTYPE names the DTD by a web address that xmllint cannot load offline, so a copy points at the installed file
for policy in packaging/helper/*.policy; do
  sed 's|"http://www.freedesktop.org/standards/PolicyKit/1/policyconfig.dtd"|"/usr/share/polkit-1/policyconfig-1.dtd"|' "$policy" > "$tmp/$(basename "$policy")"
  xmllint --noout --valid "$tmp/$(basename "$policy")"
done
# why: the unit's ExecStart is installed with the package, so verify reads a copy that points at a file that exists here
for unit in packaging/helper/*.service; do
  grep -q '^\[Unit\]' "$unit" || continue
  sed "s|^ExecStart=.*|ExecStart=/bin/true|" "$unit" > "$tmp/$(basename "$unit")"
  systemd-analyze verify "$tmp/$(basename "$unit")"
  # why: the hardening of the helper's unit (ADR 0007) must not regress; the threshold is ten times the exposure level, 1.3 today (lower is stricter), with a little room
  systemd-analyze security --offline=yes --threshold=15 "$tmp/$(basename "$unit")" > /dev/null
done
