#!/bin/sh
# Fails when a commit in the range has a header that is not Conventional Commits, or when the range itself is bad.
# sh scripts/check/commits.sh origin/dev..HEAD
set -eu
cd "$(dirname "$0")/../.."
# why: the list is captured first, so an invalid range (a ref that is not there) fails here; `for sha in $(git rev-list ...)`
# would not trip set -e and would check nothing
shas=$(git rev-list --no-merges "$1")
bad=0
for sha in $shas; do
  git log -1 --format=%s "$sha" | sh scripts/check/commit-header.sh 2>/dev/null || { git log -1 --format='%h %s' "$sha"; bad=1; }
done
[ "$bad" = 0 ] || { echo "rewrite these headers as Conventional Commits (scripts/check/commit-header.sh), e.g. feat(ui): device list (#12)" >&2; exit 1; }
