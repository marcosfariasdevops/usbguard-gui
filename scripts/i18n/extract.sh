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

# why: KI18n.i18n* is how the QML calls ki18n (ADR 0006); the bare names are for code that gets the root-context functions
find crates -name '*.qml' -not -path '*/target/*' | LC_ALL=C sort | xargs xgettext \
    --language=JavaScript --from-code=UTF-8 --add-location=file --sort-by-file \
    --package-name="$name" --msgid-bugs-address= --copyright-holder= \
    -ki18n:1 -ki18nc:1c,2 -ki18np:1,2 -ki18ncp:1c,2,3 \
    -kKI18n.i18n:1 -kKI18n.i18nc:1c,2 -kKI18n.i18np:1,2 -kKI18n.i18ncp:1c,2,3 \
    -kxi18n:1 -kxi18nc:1c,2 -kxi18np:1,2 -kxi18ncp:1c,2,3 \
    -kKI18n.xi18n:1 -kKI18n.xi18nc:1c,2 -kKI18n.xi18np:1,2 -kKI18n.xi18ncp:1c,2,3 \
    --files-from=- --output="$out" 2>/dev/null
sed -i -e '/^"POT-Creation-Date:/d' -e 's/charset=CHARSET/charset=UTF-8/' "$out"

[ $# -eq 0 ] || exit 0
for po in po/*.po; do
    [ -e "$po" ] || continue
    msgmerge --quiet --update --backup=none "$po" "$out"
done
