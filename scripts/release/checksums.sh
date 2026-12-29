#!/bin/sh
# Writes and signs the release checksum manifest with the repository's pinned public key.
set -eu
dir=$1 pub=$2
here=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
# why: callers can supply the pinned key relative to the checkout
case $pub in /*) ;; *) pub=$PWD/$pub ;; esac
cd "$dir"
rm -f SHA256SUMS SHA256SUMS.sig minisign.pub
files=$(LC_ALL=C find . -maxdepth 1 -type f ! -name 'SHA256SUMS*' ! -name minisign.pub | LC_ALL=C sort | sed 's|^\./||')
[ -n "$files" ] || { echo "no files in $dir to sum" >&2; exit 1; }
# why: one name per line, split on purpose; a release file name holds no space
# shellcheck disable=SC2086
sha256sum -- $files > SHA256SUMS
sh "$here/sign-checksums.sh" SHA256SUMS "$pub" SHA256SUMS.sig
cp "$pub" minisign.pub
printf '%s\n' "$dir/SHA256SUMS" "$dir/SHA256SUMS.sig" "$dir/minisign.pub"
