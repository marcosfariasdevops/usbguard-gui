#!/bin/sh
# The frontend boundary of ADR 0024 (docs/frontends.md), held in both directions:
# - the shared crates (core, session), the Helper and the headless frontend have no toolkit crate (Qt, CXX-Qt, GTK, libadwaita,
#   Relm4) anywhere in their dependency tree, their tests' included;
# - the Helper depends on core alone among the workspace's crates, and its tree holds no catalog reader (core's catalog feature,
#   a gettext crate): it shows no text (ADR 0026);
# - a frontend crate (crates/frontend-*) lists neither zbus nor a futures or async runtime crate among its dependencies, and its
#   sources (src/, Rust and C++) make no D-Bus call, use no daemon client, start no thread, run no executor and read no file of
#   the user's directories: that is the session's;
# - every command of the session's that a frontend with a toolkit calls is called by the headless frontend or its scenario too
#   (crates/frontend-headless/src and tests), so each command a real frontend calls is called there without a toolkit.
# Prints one line per miss and exits 1 if there is any. Run it in the dev box: sh scripts/dev/box sh scripts/check/boundary.sh
# [workspace root] (default: this repository; scripts/check/scripts.sh runs it on copies with a breach injected).
set -eu
cd "${1:-$(dirname "$0")/../..}"
misses=$(mktemp)
trap 'rm -f "$misses"' EXIT
miss() { echo "boundary: $*" >> "$misses"; }

# the crate names in a dependency tree, one per line
tree() { cargo tree --locked --prefix none --format '{p}' "$@" | sed 's/ .*//' | sort -u; }
# gio::File, glib::timeout_add*, glib::spawn_future*, MainContext spawn*, glib::user_*_dir, gio::Settings, gio::Notification and
# gio::DBus's connection, proxy, server and message types, by path or imported
gio='(File|Settings|Notification|DBus(Connection|Proxy|Server|Message|ObjectManager[A-Za-z]*|ActionGroup|MenuModel))'
gtk="gio::$gio([^A-Za-z0-9_]|\$)|usegio::(\{[^}]*[{,])?$gio([^A-Za-z0-9_]|\$)|glib::timeout_add|glib::spawn_future|MainContext[^;]*\.spawn|glib::user_[a-z_]*dir"
toolkit='^(cxx-qt.*|qt.*|gtk.*|gdk.*|libadwaita.*|relm4.*)$'

for pkg in usbguard-gui-core usbguard-gui-session usbguard-gui-helper usbguard-gui-headless; do
  for crate in $(tree -p "$pkg" -e normal,build,dev | grep -E "$toolkit" || true); do
    miss "$pkg has the toolkit crate $crate in its dependency tree"
  done
done

for crate in $(tree -p usbguard-gui-helper -e normal,build --depth 1 | grep -E '^usbguard-gui-' | grep -vx 'usbguard-gui-helper' || true); do
  [ "$crate" = usbguard-gui-core ] || miss "the helper depends on $crate; it depends on usbguard-gui-core alone"
done
# why: built on its own, as scripts/package/stage.sh builds it, nothing may turn core's catalog reader back on
if cargo tree --locked -p usbguard-gui-helper -e features | grep -q 'usbguard-gui-core feature "catalog"'; then
  miss "the helper builds with core's catalog feature"
fi
for crate in $(tree -p usbguard-gui-helper -e normal,build | grep -E '^gettext' || true); do
  miss "the helper has the gettext reader $crate in its dependency tree"
done

for manifest in crates/frontend-*/Cargo.toml; do
  [ -e "$manifest" ] || continue
  dir=${manifest%/Cargo.toml}
  pkg=$(sed -n 's/^name *= *"\(.*\)"$/\1/p' "$manifest" | head -n 1)
  for crate in $(tree -p "$pkg" -e normal --depth 1 | grep -E '^(zbus.*|zvariant.*|futures.*|tokio.*|async-.*)$' || true); do
    miss "$pkg depends on $crate: D-Bus and the executor are the session's"
  done
  # why: a comment may name what it does not do; a line that starts with // or * is not read
  find "$dir/src" -type f \( -name '*.rs' -o -name '*.cpp' -o -name '*.h' \) | LC_ALL=C sort | while IFS= read -r file; do
    awk -v file="$file" '
      /^[ \t]*(\/\/|\*|\/\*)/ { next }
      /zbus|QDBus|sd_bus/ { print file ":" NR ": a D-Bus call; the session and its desktop seam make them" }
      /usbguard_gui_core::daemon/ { print file ":" NR ": the daemon client; the session talks to the daemon (its types are re-exported by usbguard_gui_session)" }
      /(^|[^A-Za-z_])thread::|QThread|QtConcurrent|std::async|std::jthread/ { print file ":" NR ": a thread; the session owns the threads" }
      /futures_executor|block_on|tokio|async_std/ { print file ":" NR ": an executor; the session runs its own" }
      /std::fs|(^|[^A-Za-z_])fs::|File::(open|create)|read_to_string|XDG_(CONFIG|DATA|STATE|CACHE)_HOME|Dirs::|QStandardPaths|QFile|QSettings/ { print file ":" NR ": a file of the user'"'"'s; the session reads and writes them" }
    ' "$file"
    # why: GTK's ways around the session are read on the file as one line, so that a chain rustfmt broke over lines
    # (`glib::MainContext::default()` then `.spawn_local(`) and an import (`use gio::File;`, `use gio::{File, Settings};`) are found
    # too; each name ends at a word end, so gio::FileInfo and gio::SettingsBindFlags pass
    if awk '!/^[ \t]*(\/\/|\*|\/\*)/' "$file" | tr -d ' \t\n' | grep -Eq "$gtk"; then
      echo "$file: a GTK way around the session (a file, a clock, a task, a user directory, a setting, a notification or D-Bus); the session owns them"
    fi
  done >> "$misses"
done

# The session's commands: each pub fn of an `impl Session` block in crates/session/src.
commands=$(find crates/session/src -type f -name '*.rs' | LC_ALL=C sort |
  xargs sed -n '/^impl Session {/,/^}/s/.*pub \(const \)\{0,1\}fn \([a-z0-9_]*\).*/\2/p' | sort -u)
[ -n "$commands" ] || miss "no command of the session's found in crates/session/src (impl Session)"
# the Rust sources under the given directories as one line with no comment lines and no blanks, so that a call rustfmt broke over
# lines reads as one
flat() { find "$@" -type f -name '*.rs' | LC_ALL=C sort | xargs awk '!/^[ \t]*\/\//' | tr -d ' \t\n'; }
toolkit_src=$(find crates -mindepth 2 -maxdepth 2 -path 'crates/frontend-*/src' ! -path 'crates/frontend-headless/*' | LC_ALL=C sort)
if [ -n "$toolkit_src" ] && [ -d crates/frontend-headless ]; then
  called=$(mktemp)
  taken=$(mktemp)
  trap 'rm -f "$misses" "$called" "$taken"' EXIT
  # why: $toolkit_src is a list of directories, one word each
  # shellcheck disable=SC2086
  flat $toolkit_src > "$called"
  flat crates/frontend-headless/src crates/frontend-headless/tests > "$taken"
  # why: the flattened source is a very long line, which made GNU grep abort rather than report a match. Python's string
  # matcher reads the entire source once and propagates errors, instead of treating a matcher error as an unused command.
  # shellcheck disable=SC2086 # why: the command names are one argument each
  python3 - "$called" "$taken" "$misses" $commands <<'PY'
import re
import sys
from pathlib import Path

called = Path(sys.argv[1]).read_text(encoding="utf-8")
taken = Path(sys.argv[2]).read_text(encoding="utf-8")
with Path(sys.argv[3]).open("a", encoding="utf-8") as misses:
    for name in sys.argv[4:]:
        # A frontend can call a command on any value, or hand it on as a path; the headless scenario calls it on its session.
        command = re.escape(name)
        path = rf"Session::{command}([^A-Za-z0-9_]|$)"
        if re.search(rf"\.{command}\(|{path}", called) and not re.search(rf"session(\(\))?\.{command}\(|{path}", taken):
            misses.write(f"a frontend calls Session::{name}, and no step of the headless scenario does: add one to crates/frontend-headless/tests/scenario\n")
PY
fi

if [ -s "$misses" ]; then
  cat "$misses" >&2
  echo "$(wc -l < "$misses" | tr -d ' ') breaches of the frontend boundary (docs/frontends.md)" >&2
  exit 1
fi
