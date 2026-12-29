#!/bin/sh
# Signs an existing manifest and verifies it against the public key pinned in the repository.
# MINISIGN_KEY holds the contents of the unencrypted key from the release signing secret.
set -eu
manifest=$1 public_key=$2 signature=$3
[ -n "${MINISIGN_KEY:-}" ] || { echo "RELEASE_SIGNING_KEY is missing" >&2; exit 1; }
[ -s "$public_key" ] || { echo "The pinned Minisign public key is missing: $public_key" >&2; exit 1; }
[ -s "$manifest" ] || { echo "The checksum manifest is missing or empty: $manifest" >&2; exit 1; }
work=$(umask 077 && mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' "$MINISIGN_KEY" > "$work/key"
unset MINISIGN_KEY
minisign -S -s "$work/key" -x "$work/signature" -m "$manifest" >&2
minisign -V -p "$public_key" -x "$work/signature" -m "$manifest" >&2
install -m 644 "$work/signature" "$signature"
