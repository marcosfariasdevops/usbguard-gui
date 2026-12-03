#!/bin/sh
# Builds the two images CI's package jobs of a frontend (default kde) run in, together, under the tags .forgejo/workflows/ci.yml names
# for them, which carry one number:
#   .forgejo/package-build.Containerfile: Fedora 45 with git and the build dependencies scripts/package/deps.sh lists for the
#   frontend (localhost/usbguard-gui-package-build-<frontend>:<n>), for package-build
#   .forgejo/package-try.Containerfile: Fedora 45 with the runtime dependencies deps.sh lists for the frontend's, the Helper's and the
#   catalog's packages (localhost/usbguard-gui-package-try-<frontend>:<n>), for package-try (ADR 0027)
# The try installs the packages without a repository, so it has to hold the Qt and KDE Frameworks the build linked against: both images
# are built at once and without the layer cache, from the distro's packages of that moment. Run it on the runner's host (the local
# runner takes the images from this host's podman, no registry) after a change to either Containerfile or to deps.sh, with the number
# bumped in both tags in ci.yml.
#   sh scripts/package/ci-image.sh [frontend]                    build both
#   sh scripts/package/ci-image.sh --tag [build|try] [frontend]  print one tag only (default: build)
set -eu
cd "$(dirname "$0")/../.."
only=
[ "${1:-}" != --tag ] || { only=tag; shift; }
kind=build
if [ -n "$only" ]; then case ${1:-} in build | try) kind=$1; shift ;; esac; fi
frontend=${1:-}
. packaging/package.env
. scripts/package/frontend.sh
tag_of() { grep -o "localhost/$NAME-package-$1-$FRONTEND:[0-9][0-9]*" .forgejo/workflows/ci.yml | head -n 1; }
build_tag=$(tag_of build) try_tag=$(tag_of try)
[ -n "$build_tag" ] && [ -n "$try_tag" ] || { echo "no localhost/$NAME-package-build-$FRONTEND and package-try-$FRONTEND images in .forgejo/workflows/ci.yml" >&2; exit 1; }
[ "${build_tag##*:}" = "${try_tag##*:}" ] || { echo "$build_tag and $try_tag carry different numbers: bump them together" >&2; exit 1; }
if [ "$only" = tag ]; then
  if [ "$kind" = try ]; then echo "$try_tag"; else echo "$build_tag"; fi
  exit 0
fi
podman build --no-cache -t "$build_tag" --build-arg "BUILD_DEPS=$(sh scripts/package/deps.sh build rpm "$FRONTEND" | tr '\n' ' ')" \
  -f .forgejo/package-build.Containerfile .forgejo
podman build --no-cache -t "$try_tag" --build-arg "RUNTIME_DEPS=$(sh scripts/package/deps.sh try rpm "$FRONTEND")" \
  -f .forgejo/package-try.Containerfile .forgejo
