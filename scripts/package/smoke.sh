#!/bin/sh
# On the host: runs scripts/package/try.sh in a fresh podman container of the distro and architecture, so the package
# run.sh wrote to dist/ installs and starts with only what it declares.
# sh scripts/package/smoke.sh <target> [arch]
set -eu
cd "$(dirname "$0")/../.."
target=${1:?usage: sh scripts/package/smoke.sh <target> [arch]}
arch=${2:-$(uname -m)}
image=$(sh scripts/package/image.sh "$target" "$arch")
podman run --rm --platform "$(sh scripts/package/image.sh --platform "$arch")" -v "$PWD:/src:ro,z" -w /src "$image" \
  sh scripts/package/try.sh dist
