#!/bin/sh
# Prints the frontends of the project, space-separated, as .standard.toml lists them: the one list. The packaging and check
# scripts read it through here (FRONTENDS=$(sh scripts/frontends.sh)); the CI workflows cannot, so scripts/check/scripts.sh
# checks that their matrices agree with it. Fails when the list is empty.
set -eu
list=$(sed -n 's/^frontends *= *\[\(.*\)\] *$/\1/p' "$(dirname "$0")/../.standard.toml" | tr -d '",' | xargs)
[ -n "$list" ] || { echo ".standard.toml lists no frontends" >&2; exit 1; }
echo "$list"
