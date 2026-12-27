#!/bin/bash
# This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0. If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.

# The tests that need a Mac, against the LibRaw the apps ship with, not Homebrew's, which has other
# features enabled. CI and local-check.sh both run them from here, so they can't come to differ.
# Needs Rust, pkgconf and Xcode.
set -euo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd -P)"
cd "$root"
export CARGO_TARGET_DIR="$root/target"

# Sets prefix and MACOS_TARGET.
build="$root/dist/build"
# shellcheck source=libraw.sh
. "$root/packaging/macos/libraw.sh"
export PKG_CONFIG_PATH="$prefix/lib/pkgconfig"

echo "== Tests"
cargo test --locked --workspace

# A scan's date is read back through the computer's time zone. A runner's is UTC, where a wrong way
# back would pass unnoticed.
echo "== Reading a scan's date in another time zone"
TZ=Pacific/Auckland cargo test --locked -p reversal-core --test libraw_decode the_shot_is_read

echo "== Saving settings before leaving a roll"
swiftc -target "$(uname -m)-apple-macos$MACOS_TARGET" packaging/shared/SaveBeforeLeaving.swift \
  packaging/tests/SaveBeforeLeavingTests.swift -o "$build/test-save-before-leaving"
"$build/test-save-before-leaving"

echo "== The binary starts, with LibRaw linked statically"
cargo run --locked -- --version
if otool -L "$CARGO_TARGET_DIR/debug/reversal" | grep raw; then
  echo "The tests ran against a shared LibRaw, not the one the app ships with." >&2
  exit 1
fi
