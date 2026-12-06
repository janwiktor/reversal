#!/bin/bash
# This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0. If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Draws the pictures of the icon that the app shows itself, on the launch and loading screens and
# on the unlock sheet, from the app's icon, with Icon Composer's renderer, so they have the look the
# Home Screen gives it. iOS hands an app no picture
# of its own icon, so the pictures are kept in git: run this again when Reversal.icon changes.
# Needs xcode-select to point at an Xcode that has Icon Composer inside, which 26 and later do,
# and not at the Command Line Tools.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd -P)"
ictool="$(xcode-select -p)/../Applications/Icon Composer.app/Contents/Executables/ictool"
assets="$here/Reversal/Assets.xcassets"
if [ ! -x "$ictool" ]; then
  echo "Icon Composer's ictool isn't at $ictool. Point xcode-select at Xcode 26 or later." >&2
  exit 1
fi
# draw <icon> <picture, without @2x.png> <side of the icon in points> <side to keep, from the middle>
draw() {
  for scale in 2 3; do
    "$ictool" "$1" --export-image --output-file "$2@${scale}x.png" \
      --platform iOS --rendition Default --width "$3" --height "$3" --scale "$scale" >/dev/null
    test -s "$2@${scale}x.png"
    # The tool writes 16 bits a channel in Display P3. 8-bit sRGB is a third of the size, and gives
    # the launch screen, which the system draws ahead of time, no wide color to treat differently
    # from the loading screen.
    sips --matchTo "/System/Library/ColorSync/Profiles/sRGB Profile.icc" "$2@${scale}x.png" >/dev/null
    sips -c "$(($4 * scale))" "$(($4 * scale))" "$2@${scale}x.png" >/dev/null
  done
}

# The launch and loading screens show the icon's film layers alone, on their own background. So
# the icon is drawn with that background as its fill, and only its middle is kept: the part inside
# the icon's edge, where the layers are. The sizes are in points, as LoadingScreen.swift lays the
# picture out. The fill is LoadingBackground's gray.
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
cp -R "$here/../macos/Reversal.icon" "$work/Layers.icon"
sed -i '' -E 's/"solid" *: *"[^"]*"/"solid" : "srgb:0.15000,0.15000,0.15000,1.00000"/' "$work/Layers.icon/icon.json"
grep -q 'srgb:0.15000' "$work/Layers.icon/icon.json"
draw "$work/Layers.icon" "$assets/LoadingIcon.imageset/icon" 160 128

# The icon whole, as the Home Screen has it, for the unlock sheet.
draw "$here/../macos/Reversal.icon" "$assets/Icon.imageset/icon" 88 88
