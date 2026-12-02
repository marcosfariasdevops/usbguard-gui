#!/bin/sh
# Prints packaging/<app_id>.metainfo.xml with the @...@ placeholders filled in from packaging/package.env and a <release>
# for every v* tag it does not list yet, newest first, its description the notes in the tag message (scripts/release/tag.sh
# writes them; a lightweight tag gets a release without notes). While there is no tag at all the version is 0.0.0, and that
# development build gets a release dated today, so the file always lists the version it ships in.
set -eu
cd "$(dirname "$0")/../.."
. packaging/package.env
meta=packaging/$APP_ID.metainfo.xml

# Turns the notes (Markdown: "## Section" and "- item" lines) on stdin into the <description> of a release.
description() {
  awk 'function esc(s) { gsub(/&/, "\\&amp;", s); gsub(/</, "\\&lt;", s); gsub(/>/, "\\&gt;", s); return s }
    function close_list() { if (inlist) { print "        </ul>"; inlist = 0 } }
    { sub(/[ \t]+$/, "") }
    $0 == "" { next }
    { if (!started) { print "      <description>"; started = 1 } }
    /^## / { close_list(); print "        <p>" esc(substr($0, 4)) "</p>"; next }
    /^- / {
      text = substr($0, 3); gsub(/\*\*/, "", text); sub(/ \([0-9a-f]{7,}\)$/, "", text)
      if (!inlist) { print "        <ul>"; inlist = 1 }
      print "          <li>" esc(text) "</li>"; next
    }
    { close_list(); print "        <p>" esc($0) "</p>" }
    END { close_list(); if (started) print "      </description>" }'
}

release() { # version date [notes]
  printf '    <release version="%s" date="%s"' "$1" "$2"
  notes=$(printf '%s\n' "${3:-}" | description)
  if [ -n "$notes" ]; then printf '>\n%s\n    </release>\n' "$notes"; else printf ' />\n'; fi
}

new=$(
  version=$(sh scripts/release/version.sh)
  git -c versionsort.suffix=- tag -l "v$version" | grep -q . || release "$version" "$(date -u +%F)"
  git -c versionsort.suffix=- tag -l 'v[0-9]*' --sort=-v:refname --format='%(refname:short) %(creatordate:short)' 2>/dev/null |
    while read -r tag day; do
      grep -q "<release version=\"${tag#v}\"" "$meta" || release "${tag#v}" "$day" "$(if [ "$(git cat-file -t "refs/tags/$tag")" = tag ]; then git tag -l "$tag" --format='%(contents:body)'; fi)"
    done || true
)
# why: the values go into XML and into a sed replacement, where & and | (and \ for sed) mean something
fill() { printf '%s' "$1" | sed -e 's/&/\&amp;/g' -e 's/[&|\\]/\\&/g'; }
sed -e "s|@HOMEPAGE_URL@|$(fill "$HOMEPAGE_URL")|g" -e "s|@BUGTRACKER_URL@|$(fill "$BUGTRACKER_URL")|g" \
  -e "s|@CONTACT_URL@|$(fill "$CONTACT_URL")|g" -e "s|@VCS_URL@|$(fill "$VCS_URL")|g" \
  -e "s|@SCREENSHOT_BASE_URL@|$(fill "$SCREENSHOT_BASE_URL")|g" "$meta" |
  NEW=$new awk '{ print } /<releases>/ && ENVIRON["NEW"] != "" { print ENVIRON["NEW"] }'
