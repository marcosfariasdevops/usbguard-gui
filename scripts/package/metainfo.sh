#!/bin/sh
# Prints a frontend's (default kde) packaging/<app_id>.metainfo.xml with the @...@ placeholders filled in from packaging/package.env and a <release>
# for every v* tag it does not list yet, newest first, its description the notes in the tag message (scripts/release/tag.sh
# writes them; a lightweight tag gets a release without notes). While there is no tag at all the version is 0.0.0, and that
# development build gets a release dated by the commit (scripts/package/epoch.sh), so the file always lists the version it ships in.
# sh scripts/package/metainfo.sh [frontend]
set -eu
frontend=${1:-}
cd "$(dirname "$0")/../.."
. packaging/package.env
. scripts/package/frontend.sh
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

# why: each git call is its own assignment, so a git failure stops the script (set -e); in a pipeline it would pass unseen. The
# only tolerated non-zero is grep -q finding the release already listed
version=$(sh scripts/release/version.sh)
current=$(git -c versionsort.suffix=- tag -l "v$version")
tags=$(git -c versionsort.suffix=- tag -l 'v[0-9]*' --sort=-v:refname --format='%(refname:short) %(creatordate:short)')
notes_of() { # tag: the message body of an annotated tag, nothing for a lightweight one
  kind=$(git cat-file -t "refs/tags/$1")
  if [ "$kind" = tag ]; then git tag -l "$1" --format='%(contents:body)'; fi
}
new=$(
  [ -n "$current" ] || release "$version" "$(date -u -d "@$(sh scripts/package/epoch.sh)" +%F)"
  printf '%s\n' "$tags" | while read -r tag day; do
    [ -n "$tag" ] || continue
    if ! grep -q "<release version=\"${tag#v}\"" "$meta"; then
      notes=$(notes_of "$tag")
      release "${tag#v}" "$day" "$notes"
    fi
  done
)
# why: through a file: every tag's notes together pass the 128 KiB a single argument or environment variable may hold
entries=$(mktemp)
trap 'rm -f "$entries"' EXIT
[ -z "$new" ] || printf '%s\n' "$new" > "$entries"
# why: the values go into XML and into a sed replacement, where & and | (and \ for sed) mean something
fill() { printf '%s' "$1" | sed -e 's/&/\&amp;/g' -e 's/[&|\\]/\\&/g'; }
sed -e "s|@HOMEPAGE_URL@|$(fill "$HOMEPAGE_URL")|g" -e "s|@BUGTRACKER_URL@|$(fill "$BUGTRACKER_URL")|g" \
  -e "s|@CONTACT_URL@|$(fill "$CONTACT_URL")|g" -e "s|@VCS_URL@|$(fill "$VCS_URL")|g" \
  -e "s|@SCREENSHOT_BASE_URL@|$(fill "$SCREENSHOT_BASE_URL")|g" "$meta" |
  awk -v file="$entries" '{ print } /<releases>/ { while ((getline line < file) > 0) print line }'
