#!/bin/bash
# This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0. If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Takes the App Store screenshots in the simulators, into dist/app-store/screenshots, for
# store.sh upload: iPhone 6.9" and iPad 13", the sizes the store scales down for other screens.
#
#   screenshots.sh path/to/roll
#
# Builds the app, puts the roll in each simulator as a roll of its own, settings included (a
# frame mirrored once stays mirrored), sets the status bar to 9:41 with full bars, and opens the
# app. Then, screen by screen, it says what to show and waits for Return before it takes the
# picture: s skips a screen and keeps the last one taken. Scans aren't kept in git, so the roll
# comes from your own folders. The simulators are the ones named below unless IPHONE or IPAD
# names another.
#
# Saved as JPEG: the store refuses a PNG with an alpha channel, and the simulators' have one.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd -P)"
root="$(cd "$here/../.." && pwd -P)"
out="$root/dist/app-store/screenshots"
bundle=io.github.janwiktor.reversal
iphone="${IPHONE:-iPhone 18 Pro Max}"
ipad="${IPAD:-iPad Pro 13-inch (M5)}"

roll="${1:-}"
[ -d "$roll" ] || { sed -n '4,16p' "$0" | sed 's/^# \{0,1\}//'; exit 2; }
roll="$(cd "$roll" && pwd -P)"

# Name, then what to show. The order is the order in the store.
iphone_shots=(
  "01-tone|a converted frame with Tone open"
  "02-negative|Setup open, Show areas on, then the negative button tapped so the negative stays"
  "03-setup|Setup open, areas off"
  "04-crop|Crop open"
  "05-start|the start screen, from the first button in the bar"
  "06-welcome|the welcome, from the question mark on the start screen"
)
ipad_shots=(
  "01-main|the iPad turned to landscape, a converted frame, frames list open"
  "02-negative|Show areas on, then the negative button tapped so the negative stays"
  "03-batch|Select all ticked, so Save reads Save … DNGs"
  "04-start|the start screen over the editor"
)

udid_of() {
  xcrun simctl list devices available -j | python3 -c '
import json, sys
name = sys.argv[1]
for devices in json.load(sys.stdin)["devices"].values():
    for d in devices:
        if d["name"] == name:
            print(d["udid"]); sys.exit()
sys.exit(f"No simulator named {name}: set IPHONE or IPAD to one from xcrun simctl list")' "$1"
}

echo "Building the app for the simulator…"
xcodebuild -project "$here/Reversal.xcodeproj" -scheme Reversal -sdk iphonesimulator \
  -destination 'generic/platform=iOS Simulator' -derivedDataPath "$root/dist/build/ios/DerivedData" \
  CODE_SIGNING_ALLOWED=NO build -quiet
app="$root/dist/build/ios/DerivedData/Build/Products/Debug-iphonesimulator/Reversal.app"

prepare() {
  local udid=$1
  xcrun simctl bootstatus "$udid" -b > /dev/null
  xcrun simctl install "$udid" "$app"
  local documents
  documents="$(xcrun simctl get_app_container "$udid" "$bundle" data)/Documents"
  rm -rf "${documents:?}/$(basename "$roll")"
  cp -R "$roll" "$documents/"
  xcrun simctl status_bar "$udid" override --time 9:41 --batteryState charged --batteryLevel 100 \
    --cellularBars 4 --wifiBars 3 --dataNetwork wifi
  xcrun simctl launch --terminate-running-process "$udid" "$bundle" > /dev/null
}

capture() {
  local udid=$1 dir=$2 device=$3
  shift 3
  mkdir -p "$dir"
  # Device Hub shows the simulators from Xcode 27, Simulator before it.
  open -b com.apple.dt.Devices 2> /dev/null || open -a Simulator 2> /dev/null || true
  echo
  echo "$device: open the roll $(basename "$roll") from the start screen if it isn't open."
  for shot in "$@"; do
    local name="${shot%%|*}" png
    read -r -p "Show ${shot#*|}, then press Return (s to skip): " answer
    [ "$answer" = s ] && continue
    png="$scratch/$name.png"
    xcrun simctl io "$udid" screenshot "$png" > /dev/null 2>&1
    sips -s format jpeg -s formatOptions best "$png" --out "$dir/$name.jpg" > /dev/null
    echo "  $dir/$name.jpg, $(sips -g pixelWidth -g pixelHeight "$dir/$name.jpg" | awk '/pixel/{printf "%s ", $2}')"
  done
  xcrun simctl status_bar "$udid" clear
}

scratch="$(mktemp -d)"
trap 'rm -rf "$scratch"' EXIT
iphone_udid="$(udid_of "$iphone")"
ipad_udid="$(udid_of "$ipad")"
prepare "$iphone_udid"
prepare "$ipad_udid"
capture "$iphone_udid" "$out/iphone-6.9" "$iphone" "${iphone_shots[@]}"
capture "$ipad_udid" "$out/ipad-13" "$ipad" "${ipad_shots[@]}"

if command -v asc > /dev/null; then
  DO_NOT_TRACK=1 asc screenshots validate --path "$out/iphone-6.9" --device-type IPHONE_69 > /dev/null
  DO_NOT_TRACK=1 asc screenshots validate --path "$out/ipad-13" --device-type IPAD_PRO_3GEN_129 > /dev/null
  echo "The screenshots pass asc's checks: send them with store.sh upload"
fi
