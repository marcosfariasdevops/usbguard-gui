#!/bin/sh
# The Rust and QML gate, as CI runs it: formatting, clippy with warnings as errors, the tests, rustdoc with warnings as
# errors, then qmlformat and qmllint on every QML file. Run it in the dev box: sh scripts/dev/box sh scripts/check/rust.sh
set -eu
cd "$(dirname "$0")/../.."
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
# why: broken and private intra-doc links are rustdoc warnings, which pass unless they are errors
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked
qt=/usr/lib64/qt6/bin
# why: qmlformat prints the formatted file; a file that differs from its own output is unformatted, and the gate names it
# instead of rewriting it (fix with: qmlformat -i <file>)
unformatted=$(find crates -name '*.qml' -not -path '*/target/*' | sort | while read -r f; do
  "$qt/qmlformat" "$f" | cmp -s - "$f" || echo "$f"
done)
if [ -n "$unformatted" ]; then
  echo "qmlformat: these files differ from its output (run qmlformat -i on them):" >&2
  echo "$unformatted" >&2
  exit 1
fi
# why: qmllint only reads Kirigami's types from the installed module, so it gets the system QML import path, and the app's own
# module (written by build.rs under the real target dir, which CI moves with CARGO_TARGET_DIR).
# qmllint 6.11 exits 0 on warnings, so --max-warnings 0 is what makes one fail the gate; unused imports and multiline
# strings are only info by default, so they are raised to warnings
find crates -name '*.qml' -not -path '*/target/*' -print0 |
  xargs -0 -r "$qt/qmllint" --max-warnings 0 --unused-imports warning --multiline-strings warning \
    -I /usr/lib64/qt6/qml -I "${CARGO_TARGET_DIR:-target}/cxxqt/qml_modules"
