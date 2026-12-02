#!/bin/sh
# Prints the build matrix of the foreign-architecture release (.forgejo/workflows/release-foreign.yml) as one line of JSON, and
# with --targets the space-separated <target>-<arch> names scripts/release/assets.sh takes. The images and platforms come from
# scripts/package/image.sh, so there is one list. A pair with no image (Fedora has no riscv64) is left out; an empty result fails.
# sh scripts/release/foreign-matrix.sh [--targets] <aarch64|riscv64|both> [<target>...|all]
set -eu
cd "$(dirname "$0")/../.."
mode=json
if [ "${1:-}" = --targets ]; then mode=targets; shift; fi
arches=${1:?usage: sh scripts/release/foreign-matrix.sh [--targets] <aarch64|riscv64|both> [targets|all]}
distros=${2:-all}
case $arches in
  both) arches="aarch64 riscv64" ;;
  aarch64 | riscv64) ;;
  *) echo "unknown architectures $arches (aarch64, riscv64 or both)" >&2; exit 2 ;;
esac
distros=$(printf '%s' "$distros" | tr ',' ' ')
case $distros in "" | all) distros="fedora-45 debian-13 ubuntu-26.04 arch" ;; esac
json="" names=""
for arch in $arches; do
  for target in $distros; do
    # why: an unknown target is a mistake to report, a known one with no image for this architecture is just left out
    case $target in fedora-45 | debian-13 | ubuntu-26.04 | arch) ;; *) echo "unknown target $target" >&2; exit 2 ;; esac
    image=$(sh scripts/package/image.sh "$target" "$arch" 2>/dev/null) || continue
    platform=$(sh scripts/package/image.sh --platform "$arch")
    json="${json:+$json,}{\"target\":\"$target\",\"arch\":\"$arch\",\"image\":\"$image\",\"platform\":\"$platform\"}"
    names="${names:+$names }$target-$arch"
  done
done
[ -n "$json" ] || { echo "no package to build for $arches and $distros" >&2; exit 1; }
if [ "$mode" = targets ]; then echo "$names"; else echo "{\"include\":[$json]}"; fi
