#!/bin/sh
# Builds .forgejo/package-build.Containerfile, the image CI's package-build job runs in (Fedora 45 with git and the build
# dependencies of scripts/package/deps.sh), under the tag .forgejo/workflows/ci.yml names. Run it on the runner's host (the local
# runner takes the image from this host's podman, no registry) after a change to the Containerfile or to deps.sh, with the tag
# bumped in ci.yml.
#   sh scripts/package/ci-image.sh          build
#   sh scripts/package/ci-image.sh --tag    print the tag only
set -eu
cd "$(dirname "$0")/../.."
tag=$(sed -n 's/^ *image: *\(localhost\/usbguard-gui-package-build:[^ ]*\).*/\1/p' .forgejo/workflows/ci.yml | head -n 1)
[ -n "$tag" ] || { echo "no localhost/usbguard-gui-package-build image in .forgejo/workflows/ci.yml" >&2; exit 1; }
if [ "${1:-}" = --tag ]; then
  echo "$tag"
  exit 0
fi
podman build -t "$tag" --build-arg "BUILD_DEPS=$(sh scripts/package/deps.sh build rpm | tr '\n' ' ')" \
  -f .forgejo/package-build.Containerfile .forgejo
