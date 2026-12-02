#!/bin/sh
# Extracts the translatable strings of the QML into po/<name>.pot (xgettext with the KDE keywords) and merges the new
# template into every po/<lang>.po that exists. The template has no creation date, so it only changes with the strings.
# Run it in the dev box after adding or changing a string: sh scripts/dev/box sh scripts/i18n/extract.sh [outfile]
# With an outfile, writes the template there and merges nothing (scripts/check/i18n.sh uses it).
set -eu
cd "$(dirname "$0")/../.."
name=$(sed -n 's/^name *= *"\(.*\)"$/\1/p' .standard.toml)
out=${1:-po/$name.pot}
mkdir -p "$(dirname "$out")"
err=$(mktemp)
trap 'rm -f "$err"' EXIT

# why: the QML calls the root-context functions i18n, i18nc, i18np, i18ncp (ADR 0006)
find crates -name '*.qml' -not -path '*/target/*' | LC_ALL=C sort | xargs xgettext \
    --language=JavaScript --from-code=UTF-8 --add-location=file --sort-by-file \
    --no-git --package-name="$name" --msgid-bugs-address=none --copyright-holder= \
    -ki18n:1 -ki18nc:1c,2 -ki18np:1,2 -ki18ncp:1c,2,3 \
    -kKI18n.i18n:1 -kKI18n.i18nc:1c,2 -kKI18n.i18np:1,2 -kKI18n.i18ncp:1c,2,3 \
    -kxi18n:1 -kxi18nc:1c,2 -kxi18np:1,2 -kxi18ncp:1c,2,3 \
    -kKI18n.xi18n:1 -kKI18n.xi18nc:1c,2 -kKI18n.xi18np:1,2 -kKI18n.xi18ncp:1c,2,3 \
    --files-from=- --output="$out" 2> "$err" || { cat "$err" >&2; exit 1; }
# why: xgettext exits 0 on a warning (a malformed i18nc call, say) and leaves the string out of the template
if [ -s "$err" ]; then
    cat "$err" >&2
    echo "xgettext warned: fix the call above, or the string is missing from the template" >&2
    exit 1
fi
# why: --msgid-bugs-address must not be empty (xgettext warns that it was not specified), and the template has none
sed -i -e '/^"POT-Creation-Date:/d' -e 's/charset=CHARSET/charset=UTF-8/' -e 's/^"Report-Msgid-Bugs-To: none\\n"$/"Report-Msgid-Bugs-To: \\n"/' "$out"

[ $# -eq 0 ] || exit 0
for po in po/*.po; do
    [ -e "$po" ] || continue
    msgmerge --quiet --update --backup=none "$po" "$out"
done
