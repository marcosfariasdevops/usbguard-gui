#!/bin/sh
# Prints the app version: the tag CI builds, else the newest v* tag, else 0.0.0.
# why: the newest tag, not `git describe`, because release tags sit on master and dev never has them in its history
set -eu
cd "$(dirname "$0")/../.."
tag=${CI_COMMIT_TAG:-$(git -c versionsort.suffix=- tag -l 'v[0-9]*' --sort=-v:refname | head -n 1)}
tag=${tag:-v0.0.0}
echo "${tag#v}"
