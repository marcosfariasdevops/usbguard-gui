#!/bin/sh
# The tests of the shared crates (rust.sh's shared part: core, the session, the Helper, the headless frontend), run once under
# cargo-llvm-cov, and the line coverage of crates/core they reach (the logic; the frontends are bridges and the Helper is thin), then
# their doctests, which cargo-llvm-cov does not run (it would need a nightly toolchain): fails when a test fails or the coverage is
# below a floor. CI's check job runs the tests here alone (rust.sh with NO_TESTS=1), so they are
# built and run once (ADR 0027). The report goes to stdout. Run it in the dev box: sh scripts/dev/box sh scripts/check/coverage.sh
set -eu
cd "$(dirname "$0")/../.."
. packaging/package.env
FRONTENDS=$(sh scripts/frontends.sh)
# why: the floor is the line coverage measured when it was added, minus about two points (87.4% then), so a change that leaves new logic
# untested fails but noise does not; raise it when coverage grows, never lower it to make a change pass
FLOOR=85
name_of() { sed -n 's/^name *= *"\(.*\)"$/\1/p' "$1/Cargo.toml" | head -n 1; }
set --
others='' libs=''
for dir in crates/*/; do
  dir=${dir%/}
  case " $FRONTENDS " in *" ${dir#crates/frontend-} "*) continue ;; esac
  set -- "$@" -p "$(name_of "$dir")"
  [ ! -f "$dir/src/lib.rs" ] || libs="$libs -p $(name_of "$dir")"
  [ "$dir" = crates/core ] || others="$others|${dir#crates/}"
done
# why: cargo-llvm-cov finds the LLVM tools through LLVM_COV and LLVM_PROFDATA (the image sets them to the distro's llvm). The report
# counts crates/core's files alone, the other crates' are left out by name
cargo llvm-cov "$@" --locked --summary-only --fail-under-lines "$FLOOR" --ignore-filename-regex "crates/(${others#|})/"
# why: cargo test --doc fails on a package without a library (the Helper is a binary alone), so only the libraries are named; one
# argument per word, split on purpose
# shellcheck disable=SC2086
cargo test $libs --doc --locked
