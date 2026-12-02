#!/bin/sh
# Writes SHA256SUMS over every file in a directory (the packages, the Flatpak bundle, the SBOMs) and prints the paths to
# publish: SHA256SUMS, and SHA256SUMS.sig when MINISIGN_KEY (the text of an unencrypted minisign secret key) is set. Without a key
# it says so and publishes the unsigned file. Verify with: sha256sum -c SHA256SUMS; minisign -Vm SHA256SUMS -x SHA256SUMS.sig -P <key>
# MINISIGN_KEY=<key> sh scripts/release/checksums.sh <dir>
set -eu
dir=$1
cd "$dir"
rm -f SHA256SUMS SHA256SUMS.sig
# why: a fixed order, so the same files give the same SHA256SUMS
files=$(LC_ALL=C find . -maxdepth 1 -type f ! -name 'SHA256SUMS*' | LC_ALL=C sort | sed 's|^\./||')
[ -n "$files" ] || { echo "no files in $dir to sum" >&2; exit 1; }
# why: one name per line, split on purpose; a release file name holds no space
# shellcheck disable=SC2086
sha256sum -- $files > SHA256SUMS
echo "$dir/SHA256SUMS"
if [ -n "${MINISIGN_KEY:-}" ]; then
  key=$(umask 077 && mktemp)
  trap 'rm -f "$key"' EXIT
  printf '%s\n' "$MINISIGN_KEY" > "$key"
  minisign -S -s "$key" -x SHA256SUMS.sig -m SHA256SUMS >&2
  echo "$dir/SHA256SUMS.sig"
else
  echo "no signing key (RELEASE_SIGNING_KEY is not set): SHA256SUMS is published unsigned" >&2
fi
