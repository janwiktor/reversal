#!/bin/bash
# This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0. If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.

# The App Store listing of the iOS app, kept in packaging/ios/store as one plain text file per
# field, and sent to App Store Connect with asc (brew install asc).
#
#   store.sh check     checks every field against the App Store's limits, offline
#   store.sh diff      shows what push would change in App Store Connect
#   store.sh push      sends the text, the category and the review notes
#   store.sh upload    sends the screenshots in dist/app-store/screenshots, which screenshots.sh
#                      takes; add --dry-run to see what would change first
#
# The version comes from Cargo.toml and the app from APP_STORE_ID in Reversal.xcconfig, so
# neither is written here. diff, push and upload need an App Store Connect API key with the App
# Manager role, saved once with: asc auth login --name reversal --key-id … --issuer-id …
# --private-key AuthKey_….p8
#
# The review notes say SAMPLE_LINK where the sample files' address goes. The address stays out of
# git, in packaging/ios/Local.samples, and only goes to App Review.
#
# The listing's files go to App Store Connect as they are, so they carry no license notice.
# What's managed elsewhere, in App Store Connect itself: the age rating, App Privacy, price and
# availability, the review contact, and the in-app purchase.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd -P)"
root="$(cd "$here/../.." && pwd -P)"
store="$here/store"
out="$root/dist/app-store"
# asc sends usage events unless told not to.
export DO_NOT_TRACK=1

version="$(sed -n '/^\[workspace.package\]/,/^\[/s/^version *= *"\(.*\)"/\1/p' "$root/Cargo.toml")"
app="$(sed -n 's/^APP_STORE_ID *= *//p' "$here/Reversal.xcconfig")"

# Checks the fields and writes them as asc reads them, into dist/app-store/metadata. With send,
# the sample files' address must be there too; check only says it's missing, as it's kept apart.
assemble() {
  rm -rf "$out/metadata"
  python3 - "$store" "$out/metadata" "$version" "$here/Local.samples" "$1" <<'PY'
import json, pathlib, sys

store, dest, version = pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2]), sys.argv[3]
samples, sending = pathlib.Path(sys.argv[4]), sys.argv[5] == "send"
problems = []

def read(path, required=True):
    if not path.exists():
        if required:
            problems.append(f"{path.relative_to(store)} is missing")
        return None
    return path.read_text(encoding="utf-8").strip()

def limit(name, text, most, least=0, unit="characters"):
    size = len(text.encode()) if unit == "bytes" else len(text)
    if not least <= size <= most:
        problems.append(f"{name} is {size} {unit}, and must be {least} to {most}")

def write(path, data):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(data, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")

for locale_dir in sorted(p for p in store.iterdir() if p.is_dir()):
    locale = locale_dir.name
    field = lambda name, required=True: read(locale_dir / f"{name}.txt", required)
    name, subtitle = field("name"), field("subtitle")
    keywords, promo, description = field("keywords"), field("promotional_text"), field("description")
    whats_new = field("whats_new", required=False)
    urls = {key: field(key) for key in ("support_url", "marketing_url", "privacy_url")}
    if None in (name, subtitle, keywords, promo, description) or None in urls.values():
        continue
    limit(f"{locale} name", name, 30, 2)
    limit(f"{locale} subtitle", subtitle, 30)
    limit(f"{locale} promotional text", promo, 170)
    limit(f"{locale} description", description, 4000, 10)
    limit(f"{locale} keywords", keywords, 100, 1, "bytes")
    if whats_new is not None:
        limit(f"{locale} what's new", whats_new, 4000)
    words = [w.strip().lower() for w in keywords.split(",")]
    if any(w != w.strip() or not w for w in keywords.split(",")):
        problems.append(f"{locale} keywords need commas without spaces or empty entries")
    # Words in the name or subtitle already count for search: repeating them wastes room.
    title_words = set((name + " " + subtitle).lower().replace(":", " ").split())
    if repeats := sorted(set(words) & title_words):
        problems.append(f"{locale} keywords repeat the name or subtitle: {', '.join(repeats)}")
    for key, url in urls.items():
        if not url.startswith("https://"):
            problems.append(f"{locale} {key} must start with https://")
    write(dest / "app-info" / f"{locale}.json",
          {"name": name, "subtitle": subtitle, "privacyPolicyUrl": urls["privacy_url"]})
    version_fields = {"description": description, "keywords": keywords,
                      "promotionalText": promo, "supportUrl": urls["support_url"],
                      "marketingUrl": urls["marketing_url"]}
    if whats_new is not None:
        version_fields["whatsNew"] = whats_new
    write(dest / "version" / version / f"{locale}.json", version_fields)

category = read(store / "primary_category.txt")
if category:
    write(dest / "categories.json", {"primaryCategory": category})
notes = read(store / "review_notes.txt")
if notes:
    if "SAMPLE_LINK" in notes:
        link = samples.read_text(encoding="utf-8").strip() if samples.exists() else ""
        if link.startswith("https://"):
            notes = notes.replace("SAMPLE_LINK", link)
        elif sending:
            problems.append(f"{samples.name} needs the sample files' address, starting with https://")
        else:
            print(f"{samples.name} has no sample files' address yet: push needs one", file=sys.stderr)
    # Measured with the address in, as App Store Connect gets them.
    limit("review notes", notes, 4000, 0, "bytes")
    write(dest / "review-information.json", {"demoAccountRequired": False, "notes": notes})

if problems:
    print("\n".join(problems), file=sys.stderr)
    sys.exit(1)
PY
}

need_asc() {
  command -v asc > /dev/null || { echo "asc isn't installed: brew install asc" >&2; exit 1; }
}

metadata() {
  need_asc
  assemble send
  asc metadata apply --app "$app" --version "$version" --platform IOS --dir "$out/metadata" \
    --include localizations,categories,review-information "$@"
}

case "${1:-}" in
  check)
    assemble check
    echo "Listing for $version is within the limits: $out/metadata"
    ;;
  diff) metadata --dry-run ;;
  push) metadata ;;
  upload)
    need_asc
    shift
    dry=("$@")
    # The display types the screenshots are for: iPhone 6.9" and iPad 13", which the store
    # scales down for smaller screens.
    pairs=("iphone-6.9:IPHONE_69" "ipad-13:IPAD_PRO_3GEN_129")
    # Both sets must be there before either replaces what the store has.
    for pair in "${pairs[@]}"; do
      dir="$out/screenshots/${pair%%:*}"
      [ -d "$dir" ] || { echo "No screenshots in $dir: run screenshots.sh" >&2; exit 1; }
    done
    for pair in "${pairs[@]}"; do
      dir="$out/screenshots/${pair%%:*}"
      asc screenshots upload --app "$app" --version "$version" --locale en-US --path "$dir" \
        --device-type "${pair#*:}" --replace --confirm ${dry[@]+"${dry[@]}"}
    done
    ;;
  *)
    sed -n '4,19p' "$0" | sed 's/^# \{0,1\}//'
    exit 2
    ;;
esac
