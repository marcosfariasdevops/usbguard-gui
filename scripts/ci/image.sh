#!/bin/sh
# Builds the dev toolbox's image, the last stage (box) of .github/ci.Containerfile; GitHub's CI jobs build the stages they run in
# themselves (.github/workflows/ci.yml). The tag is the Containerfile's hash, localhost/<name>-ci:<hash>, so a change to the file
# names a new image and scripts/dev/box recreates the box on it.
#   sh scripts/ci/image.sh          build
#   sh scripts/ci/image.sh --tag    print the box's tag only
set -eu
cd "$(dirname "$0")/../.."
name=$(sed -n 's/^name *= *"\(.*\)"$/\1/p' .standard.toml)
tag=localhost/$name-ci:$(sha256sum .github/ci.Containerfile | cut -c1-12)
if [ "${1:-}" = --tag ]; then
  echo "$tag"
  exit 0
fi
podman build -t "$tag" -f .github/ci.Containerfile .github
