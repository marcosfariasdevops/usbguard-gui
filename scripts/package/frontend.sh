#!/bin/sh
# Sourced after packaging/package.env, from the repository root, with $frontend set (empty: kde): sets FRONTENDS (the list of
# .standard.toml, through scripts/frontends.sh), FRONTEND, PACKAGE (the frontend's package and
# binary, NAME-<frontend>), APP_ID and SUMMARY from the frontend's lines in packaging/package.env, and fails on a frontend that
# .standard.toml does not list. The one place the scripts turn a frontend's name into its identity.
#   frontend=kde; . packaging/package.env; . scripts/package/frontend.sh
FRONTEND=${frontend:-kde}
FRONTENDS=$(sh scripts/frontends.sh)
case " $FRONTENDS " in
  *" $FRONTEND "*) ;;
  *) echo "unknown frontend $FRONTEND (.standard.toml lists: $FRONTENDS)" >&2; exit 2 ;;
esac
upper=$(printf '%s' "$FRONTEND" | tr '[:lower:]-' '[:upper:]_')
# why: the variable's name is built from the frontend's; the list was checked above, so it is a plain word
eval "APP_ID=\${${upper}_APP_ID:?} SUMMARY=\${${upper}_SUMMARY:?}"
PACKAGE=$NAME-$FRONTEND
export FRONTEND PACKAGE APP_ID SUMMARY
