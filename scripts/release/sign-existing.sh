#!/bin/sh
# Upload missing signature assets without replacing an existing asset or rebuilding a release.
set -eu
tag=$1
cd "$(dirname "$0")/../.."
pub=$PWD/packaging/release/minisign.pub
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

release=$(gh release view "$tag" --json isDraft,assets)
[ "$(printf '%s' "$release" | jq -r .isDraft)" = false ] || {
  echo "Only an already published release can be signed" >&2
  exit 1
}
assets=$(printf '%s' "$release" | jq -r '.assets[].name')
has_asset() { printf '%s\n' "$assets" | grep -Fxq "$1"; }

gh release download "$tag" --dir "$work" --pattern SHA256SUMS
if has_asset minisign.pub; then
  gh release download "$tag" --dir "$work" --pattern minisign.pub
  cmp "$pub" "$work/minisign.pub"
fi

set --
if has_asset SHA256SUMS.sig; then
  gh release download "$tag" --dir "$work" --pattern SHA256SUMS.sig
  minisign -V -p "$pub" -x "$work/SHA256SUMS.sig" -m "$work/SHA256SUMS"
else
  sh scripts/release/sign-checksums.sh "$work/SHA256SUMS" "$pub" "$work/SHA256SUMS.sig"
  set -- "$work/SHA256SUMS.sig"
fi
if ! has_asset minisign.pub; then
  cp "$pub" "$work/minisign.pub"
  set -- "$@" "$work/minisign.pub"
fi
if [ "$#" -gt 0 ]; then
  gh release upload "$tag" "$@"
fi
