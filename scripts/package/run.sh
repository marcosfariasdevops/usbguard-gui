#!/bin/sh
# On the host: builds the native packages of a frontend (default kde) and the shared ones (usbguard-gui-helper,
# usbguard-gui-common) for one distro and architecture in a podman container of that distro, into dist/. A foreign architecture runs under qemu-user-static (binfmt_misc), so it is slow. The cargo registry and the
# build stay in a volume per target and architecture, so a second run rebuilds only what changed. PACKAGE_VOLUME (default
# <name>-package) prefixes the volume's name: two checkouts that build at once (worktrees) each want their own, since cargo would
# take one's compiled crates for the other's.
# PACKAGE_DIST (default dist), PACKAGE_SRC (where the source sits in the container, default /src) and PACKAGE_TARGET (cargo's target directory, default /cache/target) let scripts/package/repro.sh build twice apart.
# sh scripts/package/run.sh fedora-45|debian-13|ubuntu-26.04|arch [x86_64|aarch64|riscv64] [frontend]
set -eu
cd "$(dirname "$0")/../.."
. packaging/package.env
target=${1:?usage: sh scripts/package/run.sh <target> [arch] [frontend]}
arch=${2:-$(uname -m)} frontend=${3:-}
. scripts/package/frontend.sh
image=$(sh scripts/package/image.sh "$target" "$arch")
dist=${PACKAGE_DIST:-$PWD/dist}
src=${PACKAGE_SRC:-/src}
mkdir -p "$dist"
# why: metainfo.sh reads the release tags with git, and a worktree's .git is a file pointing at the main repository's .git, which has to
# be there at the same path
common=$(git rev-parse --path-format=absolute --git-common-dir)
# why: the mount goes in the positional parameters, so a path with a space or a glob character stays one argument
set --
[ "$common" = "$PWD/.git" ] || set -- -v "$common:$common:ro,z"
podman run --rm --platform "$(sh scripts/package/image.sh --platform "$arch")" "$@" \
  -v "$PWD:$src:ro,z" -v "$dist:/dist:z" -v "${PACKAGE_VOLUME:-$NAME-package}-$target-$arch:/cache" \
  -e APP_VERSION="$(sh scripts/release/version.sh)" -e CARGO_HOME=/cache/cargo -e RUSTUP_HOME=/cache/rustup -e CARGO_TARGET_DIR="${PACKAGE_TARGET:-/cache/target}" \
  -w "$src" "$image" sh scripts/package/build.sh /dist "$FRONTEND"
