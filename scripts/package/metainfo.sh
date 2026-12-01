#!/bin/sh
# Prints packaging/<app_id>.metainfo.xml with a <release> for every v* tag it does not list yet, newest first.
set -eu
cd "$(dirname "$0")/../.."
. packaging/package.env
meta=packaging/$APP_ID.metainfo.xml
new=$(git -c versionsort.suffix=- tag -l 'v[0-9]*' --sort=-v:refname --format='%(refname:short) %(creatordate:short)' 2>/dev/null |
  while read -r tag day; do
    grep -q "<release version=\"${tag#v}\"" "$meta" || printf '    <release version="%s" date="%s" />\n' "${tag#v}" "$day"
  done || true)
NEW=$new awk '{ print } /<releases>/ && ENVIRON["NEW"] != "" { print ENVIRON["NEW"] }' "$meta"
