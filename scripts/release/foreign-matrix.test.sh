#!/bin/sh
# Tests scripts/release/foreign-matrix.sh (run by scripts/check/packaging.sh): the entries of the matrix and the exit codes.
set -eu
cd "$(dirname "$0")/../.."
m=scripts/release/foreign-matrix.sh
fail() { echo "foreign-matrix.test: $*" >&2; exit 1; }
count() { printf '%s' "$1" | grep -o '"target"' | wc -l; }
[ "$(count "$(sh $m both all)")" -eq 7 ] || fail "both and all must give 7 entries"
[ "$(count "$(sh $m both)")" -eq 7 ] || fail "both alone must give 7 entries"
[ "$(count "$(sh $m aarch64)")" -eq 4 ] || fail "aarch64 must give 4 entries"
[ "$(count "$(sh $m riscv64)")" -eq 3 ] || fail "riscv64 must give 3 entries"
[ "$(count "$(sh $m aarch64 debian-13,debian-13,arch)")" -eq 2 ] || fail "a target given twice must count once"
[ "$(sh $m --targets riscv64 'fedora-45,arch')" = arch-riscv64 ] || fail "fedora-45 has no riscv64 image"
sh $m riscv64 fedora-45 >/dev/null 2>&1 && fail "riscv64 fedora-45 must fail"
[ "$(sh $m riscv64 fedora-45 >/dev/null 2>&1; echo $?)" -eq 1 ] || fail "riscv64 fedora-45 must exit 1"
[ "$(sh $m aarch64 nope >/dev/null 2>&1; echo $?)" -eq 2 ] || fail "an unknown target must exit 2"
[ "$(sh $m x86 >/dev/null 2>&1; echo $?)" -eq 2 ] || fail "an unknown architecture must exit 2"
printf '%s' "$(sh $m aarch64 arch)" | grep -q '"image":"localhost/usbguard-gui-foreign:arch-aarch64"' || fail "the image must be the local tag"
echo "foreign-matrix.test: ok"
