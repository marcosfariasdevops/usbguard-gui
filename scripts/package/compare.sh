#!/bin/sh
# Compares the packages of two builds of one commit by checksum, the build records (*.buildinfo) apart: those list what was
# installed and differ when a distro's repository moved between the builds, which then explains a difference in the packages.
# Prints "reproducible" and succeeds when both directories hold the same package files with the same bytes; otherwise prints
# what differs, then the records' difference, and fails.
# sh scripts/package/compare.sh <dir-a> <dir-b>
set -eu
a=$(cd "$1" && pwd) b=$(cd "$2" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
sums() { (cd "$1" && for f in *; do case $f in *.buildinfo) ;; *) [ ! -f "$f" ] || sha256sum "$f" ;; esac; done); }
sums "$a" > "$tmp/a"
sums "$b" > "$tmp/b"
[ -s "$tmp/a" ] || { echo "no package in $a" >&2; exit 1; }
if cmp -s "$tmp/a" "$tmp/b"; then echo reproducible; exit 0; fi
echo "the two builds differ ($a, $b):" >&2
diff -u "$tmp/a" "$tmp/b" >&2 || true
for r in "$a"/*.buildinfo; do
  [ -f "$r" ] || continue
  other=$b/$(basename "$r")
  [ -f "$other" ] || { echo "$(basename "$r") has no counterpart in $b" >&2; continue; }
  diff -u "$r" "$other" >&2 || echo "the build records differ: the build environment moved between the two builds" >&2
done
exit 1
