#!/bin/sh
# Prints a frontend's (default kde) packaging/<app id>.desktop with the names of its actions (ADR 0033) in every language of the
# one catalog (ADR 0026): a Name[<lang>] line for each action po/<lang>.po translates. The actions' words are messages of the
# shared code (crates/core/src/text/message/desktop.rs, desktop_action), told by their context; core's test holds the file's
# English to them. For the frontend's package (scripts/package/stage.sh) and its Flatpak.
# sh scripts/package/desktop.sh [frontend]
set -eu
frontend=${1:-}
cd "$(dirname "$0")/../.."
. packaging/package.env
. scripts/package/frontend.sh
desktop=packaging/$APP_ID.desktop
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
langs=
for po in po/*.po; do
  [ -e "$po" ] || continue
  lang=$(basename "$po" .po)
  # why: msgfmt looks a desktop file's words up by the words alone, and every message of the catalog has a context: the
  # actions' translations go into a catalog of their own without it (one line per field, so sed drops the whole context)
  msggrep --no-wrap --msgctxt --regexp='an action of the app.s desktop file' "$po" |
    msgattrib --no-wrap --translated --no-fuzzy | sed '/^msgctxt /d' > "$tmp/$lang.po"
  [ -s "$tmp/$lang.po" ] || continue
  langs="$langs $lang"
done
if [ -z "$langs" ]; then
  cat "$desktop"
  exit 0
fi
# why: only Name is looked up (the default keywords, Comment and Keywords among them, are left out): the other words of
# the file are not in the catalog
# shellcheck disable=SC2086 # why: one language per line of the list msgfmt reads beside the catalogs
printf '%s\n' $langs > "$tmp/LINGUAS"
msgfmt --desktop --keyword --keyword=Name --template="$desktop" -d "$tmp" -o "$tmp/out.desktop"
cat "$tmp/out.desktop"
