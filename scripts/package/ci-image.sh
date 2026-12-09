#!/bin/sh
# Builds the two images CI's package job of a frontend (default kde) runs in, together:
#   .github/package-build.Containerfile: Fedora 45 with git, ccache and the build dependencies scripts/package/deps.sh lists for the
#   frontend (localhost/usbguard-gui-package-build-<frontend>), where build.sh builds the packages
#   .github/package-try.Containerfile: Fedora 45 with the runtime dependencies deps.sh lists for the frontend's, the Helper's and the
#   catalog's packages (localhost/usbguard-gui-package-try-<frontend>), where try.sh installs and starts them (ADR 0027)
# The try installs the packages without a repository, so it has to hold the Qt and KDE Frameworks the build linked against: both images
# are built at once and without the layer cache, from the distro's packages of that moment. The package job of
# .github/workflows/ci.yml runs it on every run; on a workstation it reproduces that job's images.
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
build_tag=localhost/$NAME-package-build-$FRONTEND try_tag=localhost/$NAME-package-try-$FRONTEND
if [ "$only" = tag ]; then
  if [ "$kind" = try ]; then echo "$try_tag"; else echo "$build_tag"; fi
  exit 0
fi
podman build --no-cache -t "$build_tag" --build-arg "BUILD_DEPS=$(sh scripts/package/deps.sh build rpm "$FRONTEND" | tr '\n' ' ')" \
  -f .github/package-build.Containerfile .github
podman build --no-cache -t "$try_tag" --build-arg "RUNTIME_DEPS=$(sh scripts/package/deps.sh try rpm "$FRONTEND")" \
  -f .github/package-try.Containerfile .github
