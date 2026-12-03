#!/bin/sh
# Sourced after packaging/package.env, with $frontend set (empty: kde): sets FRONTEND, PACKAGE (the frontend's package and
# binary, NAME-<frontend>), APP_ID and SUMMARY from the frontend's lines in packaging/package.env, and fails on a frontend that
# file does not list. The one place the scripts turn a frontend's name into its identity.
#   frontend=kde; . packaging/package.env; . scripts/package/frontend.sh
FRONTEND=${frontend:-kde}
# why: FRONTENDS comes from packaging/package.env, which the caller sources first
# shellcheck disable=SC2153
case " $FRONTENDS " in
  *" $FRONTEND "*) ;;
  *) echo "unknown frontend $FRONTEND (packaging/package.env lists: $FRONTENDS)" >&2; exit 2 ;;
esac
upper=$(printf '%s' "$FRONTEND" | tr '[:lower:]-' '[:upper:]_')
# why: the variable's name is built from the frontend's; FRONTENDS was checked above, so it is a plain word
eval "APP_ID=\${${upper}_APP_ID:?} SUMMARY=\${${upper}_SUMMARY:?}"
PACKAGE=$NAME-$FRONTEND
export FRONTEND PACKAGE APP_ID SUMMARY
