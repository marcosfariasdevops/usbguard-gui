#!/bin/sh
# Gives a CI job its own build directory on the runner's cache volume and points /ci-target at it (ADR 0027): the cargo steps build
# with CARGO_TARGET_DIR=/ci-target. Every job sees the same path, so sccache's keys, which hold the target dir and the paths in it,
# match across pull requests; each directory is one job's of one pull request (or branch), so runs side by side never build in
# the same one, and the generated QML module (cxxqt/qml_modules) of one cannot reach another. The directory's time is set on every
# use, and directories beside it unused for two days are removed (also on the schedule, with --prune).
#   sh scripts/ci/target.sh <dir>             create <dir>, link /ci-target to it, prune its siblings
#   sh scripts/ci/target.sh --prune <parent>  prune <parent>'s directories alone
set -eu
prune() {
  [ -d "$1" ] || return 0
  find "$1" -mindepth 1 -maxdepth 1 -type d -mmin +2880 -print -exec rm -rf {} +
}
if [ "$1" = --prune ]; then
  prune "$2"
  exit 0
fi
dir=$1
mkdir -p "$dir"
touch "$dir"
prune "$(dirname "$dir")"
ln -sfn "$dir" /ci-target
echo "/ci-target -> $dir"
