#!/bin/sh
# Fails on a user-visible string in the QML that does not go through ki18n, and while po/<name>.pot is not what
# scripts/i18n/extract.sh extracts now. For the Rust messages (ADR 0026) it also fails on a message without a context, on a
# glossary term spelled otherwise than docs/glossary.md spells it, on a translation in po/<lang>.po whose placeholders are
# not the message's or that lost the message's mnemonic, on a tr() or trn() whose context or words are not literals (which
# extraction leaves out), and on a string literal in the Rust that reads like a sentence for the user but does not go
# through the text module (see "Rust text" below for how that is told). A string is "user-visible" when it is the value of one of the
# properties below; the value must be a i18n*() call (or an expression without a string literal). qsTr is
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
        /qsTr[a-zA-Z]*\(|QT_TR(ANSLATE)?_NOOP/ { print FILENAME ":" NR ": qsTr is not used; translate with i18n*"; next }
        {
            line = $0
            if (match(line, "^[ \t]*(" ENVIRON["PROPS"] ")[ \t]*:[ \t]*")) {
                value = substr(line, RLENGTH + 1)
                sub(/[ \t]*\/\/.*$/, "", value)
                value = strip(value)
                if (value ~ /["\x27`]/) print FILENAME ":" NR ": untranslated string, wrap it in i18n*(): " $0
            }
        }
    ' "$file"
done > "$misses"

# Rust text: a string literal outside crates/core/src/text that starts with a capital, has three words or more and is
# not in a log, panic, assert or Display line (nor the macro call such a line opens) reads like words for the user, which
# must be a Message of the text module. A heuristic: a literal that is not shown takes "// i18n: not shown, <why>" on its
# line or the line before. Tests are skipped (tests.rs, *_tests.rs, tests/, everything after #[cfg(test)] or mod tests),
# and the fakes the tests drive (crates/core/src/daemon/fake.rs, crates/core/src/connection/fake.rs), whose errors are
# the daemon's and the bus's own.
find crates/core/src crates/session/src crates/frontend-*/src -name '*.rs' -not -path 'crates/core/src/text/*' \
    -not -name 'tests.rs' -not -name '*_tests.rs' -not -path '*/tests/*' -not -path 'crates/core/src/daemon/fake.rs' \
    -not -path 'crates/core/src/connection/fake.rs' | LC_ALL=C sort |
    while IFS= read -r file; do
        awk '
            /^[ \t]*(#\[cfg\(test\)\]|mod tests)/ { exit }
            /^[ \t]*\/\// { marked = ($0 ~ /i18n: not shown/); next }
            skipping { if ($0 ~ /\);|\),?[ \t]*$/) skipping = 0; marked = 0; next }
            /(log::|eprintln!|println!|panic!|unreachable!|assert|expect\(|reason *=|#\[|write!|writeln!|write_str\()/ {
                if ($0 !~ /\);|\)\)?,?[ \t]*$/) skipping = 1
                marked = 0
                next
            }
            {
                line = $0
                if (line !~ /i18n: not shown/ && !marked) {
                    while (match(line, /"([^"\\]|\\.)*"/)) {
                        s = substr(line, RSTART + 1, RLENGTH - 2)
                        line = substr(line, RSTART + RLENGTH)
                        if (s ~ /^[A-Z][a-z]+ [^ ]+ [^ ]+/) print FILENAME ":" FNR ": words for the user outside the text module: " s
                    }
                }
                marked = 0
            }
        ' "$file"
    done >> "$misses"

sh scripts/i18n/extract.sh "$pot"
cmp -s "$pot" "po/$name.pot" || echo "po/$name.pot: out of date, run sh scripts/i18n/extract.sh" >> "$misses"

# The catalog's Rust messages: contexts and glossary spelling in the template, placeholders and mnemonics in each language.
# why: python3 (in the box's image) reads the .po format; a message is the Rust's when a reference names a .rs file
# shellcheck disable=SC2046
python3 - "po/$name.pot" docs/glossary.md $(find po -name '*.po' | LC_ALL=C sort) >> "$misses" <<'EOF'
import re, sys

def entries(path):
    """The entries of a .po/.pot file as dicts: refs, flags, ctx, id, plural, str (by form); obsolete ones left out."""
    out, cur, key = [], None, None
    new = lambda: {"refs": "", "flags": "", "ctx": None, "id": None, "plural": None, "str": {}}
    for raw in open(path, encoding="utf-8"):
        line = raw.rstrip("\n")
        if line.startswith("#~") or not line.strip():
            continue
        m = re.match(r'(msgctxt|msgid_plural|msgid|msgstr(?:\[(\d+)\])?)\s+"(.*)"$', line)
        starts = line.startswith("#") or (m and m.group(1) in ("msgctxt", "msgid"))
        if starts and cur is not None and cur["id"] is not None and not (m and m.group(1) == "msgid" and cur["id"] is None):
            out.append(cur)
            cur = None
        cur = cur or new()
        if line.startswith("#:"):
            cur["refs"] += line[2:]
            continue
        if line.startswith("#,"):
            cur["flags"] += line[2:]
            continue
        if line.startswith("#"):
            continue
        if m:
            word, text = m.group(1), m.group(3)
            key = ("str", int(m.group(2) or 0)) if word.startswith("msgstr") else ({"msgctxt": "ctx", "msgid": "id", "msgid_plural": "plural"}[word],)
        elif line.startswith('"') and key:
            text = line[1:-1]
        else:
            continue
        text = text.encode("utf-8").decode("unicode_escape").encode("latin-1").decode("utf-8")
        if key[0] == "str":
            cur["str"][key[1]] = cur["str"].get(key[1], "") + text
        else:
            cur[key[0]] = (cur[key[0]] or "") + text
    if cur is not None and cur["id"] is not None:
        out.append(cur)
    return [e for e in out if e["id"]]

def names(text):
    return set(re.findall(r"\{([A-Za-z0-9_]+)\}", text.replace("{{", "").replace("}}", "")))

def mnemonic(text):
    return re.search(r"_\w", text.replace("__", "")) is not None

# The tags whose messages mark a mnemonic with _, as Role::takes_mnemonic in crates/core/src/text/mod.rs has them (a
# test there reads this line), and every @label:cue.
MNEMONIC_TAGS = ("@action", "@action:button", "@action:inmenu", "@option:check", "@option:switch", "@option:radio")

def takes_mnemonic(ctx):
    tag = (ctx or "").split(" ")[0]
    return tag in MNEMONIC_TAGS or (tag.startswith("@label:") and tag != "@label:")

import pathlib

# A message's context and words are literals, or xgettext leaves the message out of the template.
literal = r'"(?:[^"\\]|\\.)*"'
calls = re.compile(r"(?<![\w])(?<!fn )(tr|trn)\(\s*+(" + literal + r"\s*+,\s*+)?(?!\))(?!" + literal + r")")
for root in ["crates/core/src/text", *sorted(map(str, pathlib.Path("crates").glob("frontend-*/src")))]:
    for path in sorted(pathlib.Path(root).rglob("*.rs")):
        if path.name == "tests.rs":
            continue
        source = path.read_text(encoding="utf-8")
        for call in calls.finditer(source):
            line = source.count("\n", 0, call.start()) + 1
            print(f"{path}:{line}: {call.group(1)}() takes its context and words as literals, or extraction leaves it out")

rust = lambda e: ".rs" in e["refs"]
template, glossary, translations = sys.argv[1], sys.argv[2], sys.argv[3:]
terms = re.findall(r"^\| \*\*(.+?)\*\*", open(glossary, encoding="utf-8").read(), re.M)
for e in filter(rust, entries(template)):
    where = f'{template}: "{e["id"]}"'
    if not e["ctx"]:
        print(f"{where}: a message without a context")
    for text in filter(None, (e["id"], e["plural"])):
        for term in terms:
            for found in re.findall(r"(?<!\w)" + re.escape(term) + r"(?!\w)", text, re.I):
                if found[1:] != term[1:]:
                    print(f'{where}: "{found}" is spelled "{term}" (docs/glossary.md)')
for po in translations:
    for e in filter(rust, entries(po)):
        if "fuzzy" in e["flags"]:
            continue
        where = f'{po}: "{e["id"]}"'
        wanted = names(e["id"]) | names(e["plural"] or "")
        for text in e["str"].values():
            if not text:
                continue
            used = names(text)
            lost = wanted - used - ({"count"} if e["plural"] else set())
            if used - wanted:
                print(f"{where}: the translation has placeholders the message lacks: {sorted(used - wanted)}")
            if lost:
                print(f"{where}: the translation lost placeholders: {sorted(lost)}")
            if takes_mnemonic(e["ctx"]) and mnemonic(e["id"]) and not mnemonic(text):
                print(f"{where}: the translation lost its mnemonic (_)")
EOF

if [ -s "$misses" ]; then
    cat "$misses"
    echo "$(wc -l < "$misses" | tr -d ' ') problems with the translatable strings" >&2
    exit 1
fi