#!/bin/sh
# On the host: runs scripts/package/try.sh in a fresh podman container of the distro and architecture, so the packages run.sh
# wrote to dist/ (a frontend, default kde, with usbguard-gui-helper and usbguard-gui-common) install and start with only what they declare.
# With "both" for the frontend, every packaged frontend installs and starts in one container, one after the other: they share the
# Helper and the catalog without a file conflict (run.sh has built each of them for the target first).
# sh scripts/package/smoke.sh <target> [arch] [frontend|both]
set -eu
cd "$(dirname "$0")/../.."
target=${1:?usage: sh scripts/package/smoke.sh <target> [arch] [frontend|both]}
arch=${2:-$(uname -m)} frontend=${3:-}
. packaging/package.env
if [ "$frontend" = both ]; then
  # why: one shell in the container runs try.sh for each frontend in turn, so the second installs beside the first
  run="for f in $(sh scripts/frontends.sh --packaged); do sh scripts/package/try.sh dist \"\$f\" || exit 1; done"
else
  . scripts/package/frontend.sh
  run="sh scripts/package/try.sh dist $FRONTEND"
fi
image=$(sh scripts/package/image.sh "$target" "$arch")
podman run --rm --platform "$(sh scripts/package/image.sh --platform "$arch")" -v "$PWD:/src:ro,z" -w /src "$image" \
  sh -c "$run"
