#!/bin/sh
# Prints the package files of the release, one per line, from the per-target directories of the build jobs: each target
# holds exactly the files of the version being released (the name carries it, as the package format writes it), and a target
# with no file, or with a file of another version (a stale one in the cache volume), fails.
# sh scripts/release/assets.sh <root> <version> <target-arch>...
set -eu
root=$1 version=$2
shift 2
# why: .deb and .rpm write a - of the version as ~, and Arch drops it
tilde=$(printf '%s' "$version" | sed 's/-/~/')
plain=$(printf '%s' "$version" | sed 's/-//')
for t; do
  dir=$root/$t/dist
  found=0
  for f in "$dir"/*; do
    [ -f "$f" ] || continue
    case $(basename "$f") in
      *"-$version"[-.]* | *"_$version"[-_.]* | *"-$tilde"[-.]* | *"_$tilde"[-_.]* | *"-$plain"[-.]* | *"_$plain"[-_.]*) ;;
      *) echo "$f is not a file of version $version" >&2; exit 1 ;;
    esac
    echo "$f"
    found=$((found + 1))
  done
  [ "$found" -gt 0 ] || { echo "no package for $t in $dir" >&2; exit 1; }
done
