#!/bin/sh
# REUSE compliance: every tracked file has a licence and a copyright holder, from the annotation in REUSE.toml, and every licence it
# names has its text in LICENSES/. Repo-owned (lint.sh is managed by the project-setup standard, so the call lives in the workflows).
# Run it in the dev box: sh scripts/dev/box sh scripts/check/reuse.sh
set -eu
cd "$(git rev-parse --show-toplevel)"
command -v reuse >/dev/null 2>&1 || { echo "reuse: not installed (the dev box has it, scripts/dev/box)" >&2; exit 1; }
reuse lint
