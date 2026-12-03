#!/bin/sh
# Extracts the translatable strings into the one template po/<name>.pot (ADR 0026): the messages of the shared code's text
# module and of the frontends' Rust (xgettext --language=Rust, the constructors tr and trn), then, while the KDE pages still
# translate with ki18n, the QML (xgettext with the KDE keywords). Merges the new template into every po/<lang>.po that exists. The template has no creation date, so it only changes with the strings.
# Run it in the dev box after adding or changing a string: sh scripts/dev/box sh scripts/i18n/extract.sh [outfile]
# With an outfile, writes the template there and merges nothing (scripts/check/i18n.sh uses it). Without one, it also writes
# the KDE frontend's Words bridge again (scripts/i18n/words.sh).
set -eu
cd "$(dirname "$0")/../.."
name=$(sed -n 's/^name *= *"\(.*\)"$/\1/p' .standard.toml)
out=${1:-po/$name.pot}
mkdir -p "$(dirname "$out")"
err=$(mktemp)
rust=$(mktemp)
trap 'rm -f "$err" "$rust" "$rust.qml"' EXIT

# why: the QML calls the root-context functions i18n, i18nc, i18np, i18ncp (ADR 0006); --force-po writes the file even when no QML
# string is left, as the pages take their words from core
find crates -name '*.qml' -not -path '*/target/*' | LC_ALL=C sort | xargs xgettext \
    --language=JavaScript --from-code=UTF-8 --add-location=file --sort-by-file --force-po \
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
# why: the constructors of crates/core/src/text: tr(context, id) and trn(context, singular, plural, count)
# a test's own messages (tests.rs) are not the app's
find crates/core/src/text crates/frontend-*/src -name '*.rs' -not -name 'tests.rs' -not -path '*/tests/*' | LC_ALL=C sort | xargs xgettext \
    --language=Rust --from-code=UTF-8 --add-location=file --sort-by-file --force-po \
    --no-git --package-name="$name" --msgid-bugs-address=none --copyright-holder= \
    -ktr:1c,2 -ktrn:1c,2,3 \
    --files-from=- --output="$rust" 2> "$err" || { cat "$err" >&2; exit 1; }
if [ -s "$err" ]; then
    cat "$err" >&2
    echo "xgettext warned: fix the call above, or the message is missing from the template" >&2
    exit 1
fi
# why: --msgid-bugs-address must not be empty (xgettext warns that it was not specified), and the template has none
for pot in "$out" "$rust"; do
    sed -i -e '/^"POT-Creation-Date:/d' -e 's/charset=CHARSET/charset=UTF-8/' -e 's/^"Report-Msgid-Bugs-To: none\\n"$/"Report-Msgid-Bugs-To: \\n"/' "$pot"
done
# why: one template from both (ADR 0026), the QML's part in its own order; a message both name is one entry
mv "$out" "$rust.qml"
msgcat --use-first --add-location=file --output-file="$out" "$rust.qml" "$rust"

[ $# -eq 0 ] || exit 0
sh scripts/i18n/words.sh
for po in po/*.po; do
    [ -e "$po" ] || continue
    msgmerge --quiet --update --backup=none "$po" "$out"
done
