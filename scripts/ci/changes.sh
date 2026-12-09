#!/bin/sh
# Whether a pull request's change concerns a CI job's build (ADR 0024: a change to one frontend does not build the other's packages;
# ADR 0027: a change to the documentation alone builds nothing). Exits 0 when the job should run, 1 when it has nothing to do (and
# says so). Anything but a pull request runs every job.
#   check shared      the shared crates' build and tests (the check job): run unless every changed file is documentation
#   check <frontend>  the frontend's own checks: run unless every changed file is documentation or in another frontend's crate; a
#                     change to the shared crates runs it, since the frontend is built on them
#   package <frontend>  its packages: run when a file they are made of changed (the package scripts and files, Cargo.lock, the
#                       catalog, the Helper, the frontend's crate, the workflows)
# Documentation is docs/ and the Markdown files at the top of the tree; no build reads them (scripts/check/docs.sh and i18n.sh,
# which do, run on every change).
# sh scripts/ci/changes.sh check|package shared|<frontend> <event> [<base ref>]
set -eu
kind=$1 part=$2 event=$3 base=${4:-}
[ "$event" = pull_request ] || exit 0
changed=$(git diff --name-only "origin/$base...HEAD")
built=$(printf '%s\n' "$changed" | grep -Ev '^(docs/|[^/]+\.md$)' || true)
case $kind-$part in
  check-shared)
    [ -z "$built" ] || exit 0
    echo "only documentation changed: nothing to build" ;;
  check-*)
    if printf '%s\n' "$built" | grep -v '^crates/frontend-' | grep -q . ||
      printf '%s\n' "$built" | grep -q "^crates/frontend-$part/"; then
      exit 0
    fi
    echo "only documentation or other frontends changed: nothing to check for $part" ;;
  package-shared) echo "no packages of the shared part alone: name a frontend" >&2; exit 2 ;;
  package-*)
    if printf '%s\n' "$changed" |
      grep -Eq "^(scripts/package/|packaging/|Cargo\.lock$|po/|crates/helper/|crates/frontend-$part/|\.github/workflows/ci\.yml$|\.github/package-[a-z]+\.Containerfile$)"; then
      exit 0
    fi
    echo "no file of the $part packages changed: none is built" ;;
  *) echo "usage: sh scripts/ci/changes.sh check|package shared|<frontend> <event> [<base ref>]" >&2; exit 2 ;;
esac
exit 1
