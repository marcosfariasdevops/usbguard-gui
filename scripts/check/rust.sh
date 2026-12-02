#!/bin/sh
# The Rust and QML gate, as CI runs it: formatting, clippy with warnings as errors, the tests, then qmllint on every
# QML file. Run it in the dev box: sh scripts/dev/box sh scripts/check/rust.sh
set -eu
cd "$(dirname "$0")/../.."
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
# why: qmllint only reads Kirigami's types from the installed module, so it gets the system QML import path, and the app's own
# module (dev.marcosfarias.usbguardgui, written by build.rs under the real target dir, which CI moves with CARGO_TARGET_DIR).
# qmllint 6.11 exits 0 on warnings, so --max-warnings 0 is what makes one fail the gate
find crates -name '*.qml' -not -path '*/target/*' -print0 |
  xargs -0 -r /usr/lib64/qt6/bin/qmllint --max-warnings 0 -I /usr/lib64/qt6/qml -I "${CARGO_TARGET_DIR:-target}/cxxqt/qml_modules"
