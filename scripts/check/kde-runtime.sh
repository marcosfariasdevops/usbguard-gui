#!/bin/sh
# Runs the real KDE frontend against the screenshot fixture with Qt diagnostics made fatal.
# KDE_RUNTIME_STRICT_ZERO=1 also rejects the temporary, exact stock Breeze exception.
# No screenshots are committed; the private session/system buses never reach the user's USBGuard daemon.
set -eu
# This fixture contains translated text and Qt requires a Unicode locale.
export LC_ALL=C.UTF-8
cd "$(dirname "$0")/../.."
case ${KDE_RUNTIME_STRICT_ZERO:-0} in
  0) allow_known=1 ;;
  1) allow_known=0 ;;
  *) echo "KDE_RUNTIME_STRICT_ZERO must be 0 or 1" >&2; exit 2 ;;
esac
python3 scripts/check/qt-runtime-log.py --self-test
shots=$(mktemp -d)
trap 'rm -rf "$shots"' EXIT
failed=0
for style in org.kde.desktop org.kde.union; do
  for color in dark light; do
    echo "Checking Qt runtime: $style ($color)"
    if ! SCREENSHOTS_STYLE=$style SCREENSHOTS_COLOR_SCHEME=$color SCREENSHOTS_DIR="$shots/$style-$color" \
      SCREENSHOTS_PROFILE=debug SCREENSHOTS_STRICT=1 SCREENSHOTS_ALLOW_KIRIGAMI_633=$allow_known sh scripts/package/screenshots.sh kde; then
      failed=1
    fi
  done
done

exit "$failed"
