#!/bin/sh
# Sets this machine up for the repo, idempotently: checks that gh (GitHub's CLI, for issues and pull requests) is there and logged
# in, enables the git hooks, then builds the image .github/ci.Containerfile describes and a toolbox from it, rebuilt when the file
# changes (scripts/ci/image.sh). The repo's tools live in the box (scripts/dev/box), not on the host.
#   sh scripts/dev/setup.sh
set -eu
cd "$(dirname "$0")/../.."
name=$(sed -n 's/^name *= *"\(.*\)"$/\1/p' .standard.toml)
[ -n "$name" ] || { echo "no name in .standard.toml" >&2; exit 1; }

# gh: the forge is GitHub (ADR 0035); gh is the host's, not the repo's tooling, so it is checked, not installed
if ! command -v gh >/dev/null; then
  echo "gh: not installed; install GitHub's CLI (dnf install gh) and run gh auth login" >&2
elif gh auth status >/dev/null 2>&1; then
  echo "gh: logged in"
else
  echo "gh: not logged in; run gh auth login" >&2
fi

# hooks
git config core.hooksPath scripts/hooks
echo "hooks: scripts/hooks"

# the dev and CI image, and the toolbox
tag=$(sh scripts/ci/image.sh --tag)
if podman image exists "$tag"; then
  echo "image $tag is there"
else
  sh scripts/ci/image.sh
fi
# why: compare image ids, not tags, so a box made before the image was rebuilt is made again
id=$(podman image inspect "$tag" --format '{{.Id}}')
current=$(podman container inspect "$name" --format '{{.Image}}' 2>/dev/null || true)
if [ "$current" = "$id" ]; then
  echo "toolbox $name is on $tag"
else
  [ -z "$current" ] || toolbox rm -f "$name" >/dev/null
  toolbox create -y -c "$name" -i "$tag" >/dev/null
  echo "toolbox $name created from $tag"
fi
