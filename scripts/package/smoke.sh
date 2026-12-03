#!/bin/sh
# On the host: runs scripts/package/try.sh in a fresh podman container of the distro and architecture, so the packages run.sh
# wrote to dist/ (a frontend, default kde, with usbguard-gui-helper and usbguard-gui-common) install and start with only what they declare.
# sh scripts/package/smoke.sh <target> [arch] [frontend]
set -eu
cd "$(dirname "$0")/../.."
target=${1:?usage: sh scripts/package/smoke.sh <target> [arch] [frontend]}
arch=${2:-$(uname -m)} frontend=${3:-}
. packaging/package.env
. scripts/package/frontend.sh
image=$(sh scripts/package/image.sh "$target" "$arch")
podman run --rm --platform "$(sh scripts/package/image.sh --platform "$arch")" -v "$PWD:/src:ro,z" -w /src "$image" \
  sh scripts/package/try.sh dist "$FRONTEND"
