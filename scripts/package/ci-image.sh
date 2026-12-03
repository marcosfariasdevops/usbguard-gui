#!/bin/sh
# Builds .forgejo/package-build.Containerfile for a frontend (default kde), the image CI's package-build job of that frontend runs in
# (Fedora 45 with git and the build dependencies scripts/package/deps.sh lists for it), under the tag .forgejo/workflows/ci.yml names
# (localhost/usbguard-gui-package-build-<frontend>:<n>). Run it on the runner's host (the local runner takes the image from this host's
# podman, no registry) after a change to the Containerfile or to deps.sh, with the tag bumped in ci.yml.
#   sh scripts/package/ci-image.sh [frontend]          build
#   sh scripts/package/ci-image.sh --tag [frontend]    print the tag only
set -eu
cd "$(dirname "$0")/../.."
only=
[ "${1:-}" != --tag ] || { only=tag; shift; }
frontend=${1:-}
. packaging/package.env
. scripts/package/frontend.sh
tag=$(grep -o "localhost/$NAME-package-build-$FRONTEND:[0-9][0-9]*" .forgejo/workflows/ci.yml | head -n 1)
[ -n "$tag" ] || { echo "no localhost/$NAME-package-build-$FRONTEND image in .forgejo/workflows/ci.yml" >&2; exit 1; }
if [ "$only" = tag ]; then
  echo "$tag"
  exit 0
fi
podman build -t "$tag" --build-arg "BUILD_DEPS=$(sh scripts/package/deps.sh build rpm "$FRONTEND" | tr '\n' ' ')" \
  -f .forgejo/package-build.Containerfile .forgejo
