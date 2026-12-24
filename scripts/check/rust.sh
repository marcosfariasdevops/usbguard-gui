#!/bin/sh
# The Rust and QML gate, as CI runs it: formatting, clippy with warnings as errors, the tests, rustdoc with warnings as
# errors, then qmlformat and qmllint on every QML file. Run it in the dev box: sh scripts/dev/box sh scripts/check/rust.sh
# With a part it checks that part's crates alone, as the CI job of that part runs it in its own image:
#   sh scripts/check/rust.sh             the whole workspace (the dev box)
#   sh scripts/check/rust.sh shared      every crate but the frontends .standard.toml lists (frontends = ["kde"] leaves out
#                                        crates/frontend-kde), in the base image; the whole workspace when it lists none
#   sh scripts/check/rust.sh <frontend>  crates/frontend-<frontend>, in that frontend's image
# NO_TESTS=1 leaves out cargo test.
set -eu
cd "$(dirname "$0")/../.."
frontends=$(sed -n 's/^frontends *= *\[\(.*\)\] *$/\1/p' .standard.toml | tr -d '",')
part=${1:-}
if [ -z "$part" ] || { [ "$part" = shared ] && [ -z "$frontends" ]; }; then
  dirs=crates
  set -- --workspace
  cargo fmt --all --check
else
  case $part in
    shared)
      dirs=
      for dir in crates/*/; do
        dir=${dir%/}
        case " $frontends " in *" ${dir#crates/frontend-} "*) continue ;; esac
        dirs="$dirs $dir"
      done ;;
    *)
      [ -f "crates/frontend-$part/Cargo.toml" ] || { echo "no crate crates/frontend-$part" >&2; exit 2; }
      dirs=crates/frontend-$part ;;
  esac
  set --
  for dir in $dirs; do set -- "$@" -p "$(sed -n 's/^name *= *"\(.*\)"$/\1/p' "$dir/Cargo.toml" | head -n 1)"; done
  cargo fmt "$@" --check
fi
cargo clippy "$@" --all-targets --locked -- -D warnings
# why: a CI job that runs the tests elsewhere (under coverage, say) sets NO_TESTS=1 so they do not run twice
[ -n "${NO_TESTS:-}" ] || cargo test "$@" --locked
# why: broken and private intra-doc links are rustdoc warnings, which pass unless they are errors
RUSTDOCFLAGS="-D warnings" cargo doc "$@" --no-deps --locked
# why: the part's QML files; a part without any (the shared crates) has nothing to format or lint, and its image no Qt tools
# shellcheck disable=SC2086 # why: $dirs is a list of crate directories, split on purpose
qml=$(find $dirs -name '*.qml' -not -path '*/target/*' | sort)
[ -n "$qml" ] || exit 0
qt=/usr/lib64/qt6/bin
# why: qmlformat prints the formatted file; a file that differs from its own output is unformatted, and the gate names it
# instead of rewriting it (fix with: qmlformat -i <file>)
unformatted=$(printf '%s\n' "$qml" | while read -r f; do
  "$qt/qmlformat" "$f" | cmp -s - "$f" || echo "$f"
done)
if [ -n "$unformatted" ]; then
  echo "qmlformat: these files differ from its output (run qmlformat -i on them):" >&2
  echo "$unformatted" >&2
  exit 1
fi
# why: CXX-Qt runs qmltyperegistrar without Qt's own metatypes, and from Qt 6.12 on that writes each Qt type it does not find (QString,
# QStringList) into the module as opaque, which hides its members from qmllint. It reads a copy without those lines
types=$(mktemp -d)
trap 'rm -rf "$types"' EXIT
cp -R "${CARGO_TARGET_DIR:-target}/cxxqt/qml_modules/." "$types"
find "$types" -name '*.qmltypes' -exec sed -i '/isTypeOpaque: true/d' {} +
# why: qmllint only reads Kirigami's types from the installed module, so it gets the system QML import path, and the app's own
# module (written by build.rs under the real target dir, which CI moves with CARGO_TARGET_DIR; the copy above).
# qmllint 6.11 exits 0 on warnings, so --max-warnings 0 is what makes one fail the gate; unused imports and multiline
# strings are only info by default, so they are raised to warnings
printf '%s\n' "$qml" | tr '\n' '\0' |
  xargs -0 -r "$qt/qmllint" --max-warnings 0 --unused-imports warning --multiline-strings warning \
    -I /usr/lib64/qt6/qml -I "$types"
