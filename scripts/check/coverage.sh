#!/bin/sh
# Line coverage of crates/core (the logic and its tests; the frontends are bridges and helper is thin), failing below a floor. The report
# goes to stdout. Run it in the dev box: sh scripts/dev/box sh scripts/check/coverage.sh
set -eu
cd "$(dirname "$0")/../.."
# why: the floor is the line coverage measured when it was added, minus about two points (87.4% then), so a change that leaves new logic
# untested fails but noise does not; raise it when coverage grows, never lower it to make a change pass
FLOOR=85
# why: cargo-llvm-cov finds the LLVM tools through LLVM_COV and LLVM_PROFDATA (the image sets them to the distro's llvm)
exec cargo llvm-cov --package usbguard-gui-core --locked --summary-only --fail-under-lines "$FLOOR"
