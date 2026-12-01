#!/bin/sh
# Uploads files to the Forgejo release of a tag, making the release first when there is none: the tag's notes (the
# annotated tag message scripts/release/tag.sh writes) are its text, and a -alpha.N or -beta.N tag is a pre-release.
# sh scripts/release/upload.sh <api-url> <token> <tag> <file>...
set -eu
api=$1 auth="Authorization: token $2" tag=$3
shift 3
release_id() { curl -sf -H "$auth" "$api/releases/tags/$tag" | jq -r .id; }
id=$(release_id || true)
if [ -z "$id" ]; then
  notes=$(git tag -l "$tag" --format='%(contents:body)')
  case $tag in *-*) pre=true ;; *) pre=false ;; esac
  # why: the release jobs run side by side; when another one made the release first, the POST fails and the lookup finds it
  jq -n --arg t "$tag" --arg b "$notes" --argjson p "$pre" '{tag_name: $t, name: $t, body: $b, prerelease: $p}' |
    curl -sf -X POST -H "$auth" -H 'Content-Type: application/json' -d @- "$api/releases" >/dev/null || true
  for attempt in 1 2 3 4 5; do
    id=$(release_id || true)
    [ -n "$id" ] && break
    sleep 5
  done
  [ -n "$id" ] || { echo "no release for $tag and it could not be made" >&2; exit 1; }
fi
for f; do
  curl -sf -X POST -H "$auth" -F "attachment=@$f" "$api/releases/$id/assets?name=$(basename "$f")" >/dev/null
  echo "uploaded $(basename "$f") to release $tag"
done
