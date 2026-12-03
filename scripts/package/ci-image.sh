#!/bin/sh
# Builds the images CI's package jobs of a frontend (default kde) run in, under the tags .forgejo/workflows/ci.yml names:
#   build  .forgejo/package-build.Containerfile: Fedora 45 with git and the build dependencies scripts/package/deps.sh lists for the
#          frontend (localhost/usbguard-gui-package-build-<frontend>:<n>), for package-build
#   try    .forgejo/package-try.Containerfile: Fedora 45 with the runtime dependencies deps.sh lists for the frontend's, the Helper's
#          and the catalog's packages (localhost/usbguard-gui-package-try-<frontend>:<n>), for package-try (ADR 0027)
# Run it on the runner's host (the local runner takes the image from this host's podman, no registry) after a change to the
# Containerfile or to deps.sh, with the tag bumped in ci.yml.
#   sh scripts/package/ci-image.sh [build|try] [frontend]          build (default: build)
#   sh scripts/package/ci-image.sh --tag [build|try] [frontend]    print the tag only
set -eu
cd "$(dirname "$0")/../.."
only=
[ "${1:-}" != --tag ] || { only=tag; shift; }
kind=build
case ${1:-} in build | try) kind=$1; shift ;; esac
frontend=${1:-}
. packaging/package.env
. scripts/package/frontend.sh
tag=$(grep -o "localhost/$NAME-package-$kind-$FRONTEND:[0-9][0-9]*" .forgejo/workflows/ci.yml | head -n 1)
[ -n "$tag" ] || { echo "no localhost/$NAME-package-$kind-$FRONTEND image in .forgejo/workflows/ci.yml" >&2; exit 1; }
if [ "$only" = tag ]; then
  echo "$tag"
  exit 0
fi
case $kind in
  build)
    podman build -t "$tag" --build-arg "BUILD_DEPS=$(sh scripts/package/deps.sh build rpm "$FRONTEND" | tr '\n' ' ')" \
      -f .forgejo/package-build.Containerfile .forgejo ;;
  try)
    podman build -t "$tag" --build-arg "RUNTIME_DEPS=$(sh scripts/package/deps.sh try rpm "$FRONTEND")" \
      -f .forgejo/package-try.Containerfile .forgejo ;;
esac
