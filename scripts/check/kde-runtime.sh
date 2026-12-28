#!/bin/sh
# Runs the real KDE frontend against the screenshot fixture with Qt runtime warnings and criticals made fatal.
# No screenshots are committed; the private session/system buses never reach the user's USBGuard daemon.
set -eu
# This fixture contains translated text and Qt requires a Unicode locale.
export LC_ALL=C.UTF-8
cd "$(dirname "$0")/../.."
shots=$(mktemp -d)
trap 'rm -rf "$shots"' EXIT
failed=0
for style in org.kde.desktop org.kde.union; do
  for color in dark light; do
    echo "Checking Qt runtime: $style ($color)"
    if ! SCREENSHOTS_STYLE=$style SCREENSHOTS_COLOR_SCHEME=$color SCREENSHOTS_DIR="$shots/$style-$color" \
      SCREENSHOTS_PROFILE=debug SCREENSHOTS_STRICT=1 sh scripts/package/screenshots.sh kde; then
      failed=1
    fi
  done
done

exit "$failed"
