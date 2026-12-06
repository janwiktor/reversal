#!/bin/bash
# This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0. If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Draws the icon that the launch screen and the loading screen show, from the app's icon, with
# Icon Composer's renderer, so it has the look the Home Screen gives it. iOS hands an app no picture
# of its own icon, so the pictures are kept in git: run this again when Reversal.icon changes.
# Needs xcode-select to point at an Xcode that has Icon Composer inside, which 26 and later do,
# and not at the Command Line Tools.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd -P)"
ictool="$(xcode-select -p)/../Applications/Icon Composer.app/Contents/Executables/ictool"
set="$here/Reversal/Assets.xcassets/LoadingIcon.imageset"
if [ ! -x "$ictool" ]; then
  echo "Icon Composer's ictool isn't at $ictool. Point xcode-select at Xcode 26 or later." >&2
  exit 1
fi
# In points, as LoadingScreen.swift lays it out.
size=120
for scale in 2 3; do
  "$ictool" "$here/../macos/Reversal.icon" --export-image --output-file "$set/icon@${scale}x.png" \
    --platform iOS --rendition Default --width "$size" --height "$size" --scale "$scale" >/dev/null
  test -s "$set/icon@${scale}x.png"
  # The tool writes 16 bits a channel in Display P3. 8-bit sRGB is a third of the size, and gives
  # the launch screen, which the system draws ahead of time, no wide color to treat differently
  # from the loading screen.
  sips --matchTo "/System/Library/ColorSync/Profiles/sRGB Profile.icc" "$set/icon@${scale}x.png" >/dev/null
done
