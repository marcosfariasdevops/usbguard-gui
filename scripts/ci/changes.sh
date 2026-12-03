#!/bin/sh
# Whether a pull request's change concerns a frontend's CI job (ADR 0024: a change to one frontend does not build the other's
# packages). Exits 0 when the job should run, 1 when it has nothing to do (and says so). Anything but a pull request runs every job.
#   check    the frontend's own checks: run unless every changed file is in another frontend's crate
#   package  its packages: run when a file they are made of changed (the package scripts and files, Cargo.lock, the catalog, the
#            Helper, the frontend's crate, the workflows)
# sh scripts/ci/changes.sh check|package <frontend> <event> [<base ref>]
set -eu
kind=$1 frontend=$2 event=$3 base=${4:-}
[ "$event" = pull_request ] || exit 0
changed=$(git diff --name-only "origin/$base...HEAD")
case $kind in
  check)
    if printf '%s\n' "$changed" | grep -v '^crates/frontend-' | grep -q . ||
      printf '%s\n' "$changed" | grep -q "^crates/frontend-$frontend/"; then
      exit 0
    fi
    echo "only other frontends changed: nothing to check for $frontend" ;;
  package)
    if printf '%s\n' "$changed" |
      grep -Eq "^(scripts/package/|packaging/|Cargo\.lock$|po/|crates/helper/|crates/frontend-$frontend/|\.forgejo/workflows/)"; then
      exit 0
    fi
    echo "no file of the $frontend packages changed: none is built" ;;
  *) echo "usage: sh scripts/ci/changes.sh check|package <frontend> <event> [<base ref>]" >&2; exit 2 ;;
esac
exit 1
