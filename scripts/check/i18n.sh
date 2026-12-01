#!/bin/sh
# Fails on a user-visible string in the QML that does not go through ki18n, and while po/<name>.pot is not what
# scripts/i18n/extract.sh extracts from the QML now. A string is "user-visible" when it is the value of one of the
# properties below; the value must be a KI18n.i18n*() call (or an expression without a string literal). qsTr is
# refused too: the app translates with ki18n (ADR 0006). A property whose value spans several lines is not read.
# Prints one line per miss and exits 1 if there is any. Run it in the dev box: sh scripts/dev/box sh scripts/check/i18n.sh
set -eu
cd "$(dirname "$0")/../.."
name=$(sed -n 's/^name *= *"\(.*\)"$/\1/p' .standard.toml)

props='text|title|subtitle|description|label|placeholderText|toolTip|headerText|displayName|checkedText|summary|helpfulAction|explanation|Accessible\.name|Accessible\.description|ToolTip\.text|Kirigami\.FormData\.label|Kirigami\.Settings\.[A-Za-z]+Text'
misses=$(mktemp)
pot=$(mktemp)
trap 'rm -f "$misses" "$pot"' EXIT

find crates -name '*.qml' -not -path '*/target/*' | LC_ALL=C sort | while IFS= read -r file; do
    # why: props goes in through the environment, awk -v would read its backslashes as escapes
    PROPS="$props" awk '
        function strip(s,   prev, head, call, name, rest) {
            # peel calls from the inside: a ki18n call vanishes, a call of anything else becomes X (or keeps a quote
            # when its arguments hold a literal), so what is left holds only literals outside a translation
            do {
                prev = s
                if (match(s, /[A-Za-z0-9_.]*\([^()]*\)/)) {
                    head = substr(s, 1, RSTART - 1)
                    call = substr(s, RSTART, RLENGTH)
                    rest = substr(s, RSTART + RLENGTH)
                    name = call; sub(/\(.*$/, "", name)
                    if (name ~ /^(KI18n\.)?x?i18n[a-z]*$/) call = ""
                    else if (call ~ /["\x27`]/) call = "\""
                    else call = "X"
                    s = head call rest
                }
            } while (s != prev)
            return s
        }
        /^[ \t]*\/\// { next }
        /qsTr[a-zA-Z]*\(|QT_TR(ANSLATE)?_NOOP/ { print FILENAME ":" NR ": qsTr is not used; translate with KI18n.i18n*"; next }
        {
            line = $0
            if (match(line, "^[ \t]*(" ENVIRON["PROPS"] ")[ \t]*:[ \t]*")) {
                value = substr(line, RLENGTH + 1)
                sub(/[ \t]*\/\/.*$/, "", value)
                value = strip(value)
                if (value ~ /["\x27`]/) print FILENAME ":" NR ": untranslated string, wrap it in KI18n.i18n*(): " $0
            }
        }
    ' "$file"
done > "$misses"

sh scripts/i18n/extract.sh "$pot"
cmp -s "$pot" "po/$name.pot" || echo "po/$name.pot: out of date, run sh scripts/i18n/extract.sh" >> "$misses"

if [ -s "$misses" ]; then
    cat "$misses"
    echo "$(wc -l < "$misses" | tr -d ' ') problems with the translatable strings" >&2
    exit 1
fi
