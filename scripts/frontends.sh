#!/bin/sh
# Prints the frontends of the project, space-separated: with no argument every frontend .standard.toml lists (each has a crate
# and a CI job), with --packaged those PACKAGED_FRONTENDS in packaging/package.env names (each has packages, a Flatpak and a
# release), which must be among the first. The check and packaging scripts read the lists through here; the CI workflows cannot,
# so scripts/check/scripts.sh checks that they agree with them. Fails when a list is empty.
#   FRONTENDS=$(sh scripts/frontends.sh)
#   FRONTENDS=$(sh scripts/frontends.sh --packaged)
set -eu
root=$(dirname "$0")/..
list=$(sed -n 's/^frontends *= *\[\(.*\)\] *$/\1/p' "$root/.standard.toml" | tr -d '",' | xargs)
[ -n "$list" ] || { echo ".standard.toml lists no frontends" >&2; exit 1; }
case ${1:-} in
  '') echo "$list" ;;
  --packaged)
    packaged=$(sed -n 's/^PACKAGED_FRONTENDS="\(.*\)"$/\1/p' "$root/packaging/package.env" | xargs)
    [ -n "$packaged" ] || { echo "packaging/package.env packages no frontend (PACKAGED_FRONTENDS)" >&2; exit 1; }
    for frontend in $packaged; do
      case " $list " in *" $frontend "*) ;; *) echo "packaging/package.env packages $frontend, which .standard.toml does not list" >&2; exit 1 ;; esac
    done
    echo "$packaged" ;;
  *) echo "usage: sh scripts/frontends.sh [--packaged]" >&2; exit 2 ;;
esac
