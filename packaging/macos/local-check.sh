#!/bin/bash
# This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0. If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Checks the current branch's last commit on this Mac, pushes it, and marks it on GitHub as passed.
# CI then skips its own macOS tests, so a pull request doesn't wait for a runner when GitHub is
# short of Macs. Runs test.sh, and builds the iOS app with this Mac's Xcode.
#
#   packaging/macos/local-check.sh [options for git push, such as --force-with-lease]
#
# It checks the commit in a clone of its own, in dist/local-check, so uncommitted changes neither
# count nor get in the way. CI takes the mark only from the repo's owner, so gh has to be signed in
# as them, and only while the branch has everything in the one it merges into. Needs an Apple Silicon
# Mac, what the Mac and iOS apps need to build, and gh.
set -euo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd -P)"
cd "$root"

# One at a time: a second one would change the clone while the first tests it. The system lets go of
# the lock when this ends, however it ends.
if [ "${LOCAL_CHECK_LOCKED:-}" != "$root" ]; then
  mkdir -p dist
  status=0
  LOCAL_CHECK_LOCKED="$root" lockf -s -k -t 0 dist/local-check.lock "$root/packaging/macos/local-check.sh" "$@" || status=$?
  if [ "$status" = 75 ]; then
    echo "A local check is already running in this folder." >&2
  fi
  exit "$status"
fi

if [ "$(uname -m)" != arm64 ]; then
  echo "This stands in for tests on Apple Silicon, so it needs an Apple Silicon Mac." >&2
  exit 1
fi
branch="$(git symbolic-ref --quiet --short HEAD || true)"
if [ -z "$branch" ] || [ "$branch" = main ]; then
  echo "Switch to the pull request's branch first." >&2
  exit 1
fi
commit="$(git rev-parse HEAD)"
repo="$(gh repo view --json nameWithOwner --jq .nameWithOwner)"
if [ "$(gh api user --jq .login)" != "${repo%%/*}" ]; then
  echo "CI only takes the mark from ${repo%%/*}: sign in to gh as them." >&2
  exit 1
fi
base="$(gh pr view "$branch" --json baseRefName --jq .baseRefName 2>/dev/null || echo main)"
git fetch --quiet origin "$base"
if ! git merge-base --is-ancestor FETCH_HEAD "$commit"; then
  echo "The branch is behind $base, so CI wouldn't take the mark: bring it up to date first." >&2
  exit 1
fi

# Kept between runs, so that only what changed is built again.
clone="$root/dist/local-check"
if [ ! -e "$clone/.git" ]; then
  git clone --quiet --shared --no-checkout "$root" "$clone"
fi
git -C "$clone" checkout --quiet --force --detach "$commit"
echo "Checking $(git log -1 --format='%h %s' "$commit")"

ios_log="$clone/dist/ios-build.log"
mkdir -p "$clone/dist"
xcodebuild -project "$clone/packaging/ios/Reversal.xcodeproj" -scheme Reversal -configuration Release \
  -sdk iphonesimulator -destination 'generic/platform=iOS Simulator' \
  -derivedDataPath "$clone/dist/build/ios/DerivedData" CODE_SIGNING_ALLOWED=NO build >"$ios_log" 2>&1 &
ios_build=$!
trap 'kill "$ios_build" 2>/dev/null || true; wait "$ios_build" 2>/dev/null || true' EXIT
"$clone/packaging/macos/test.sh"
echo "== The iOS app builds"
if ! wait "$ios_build"; then
  tail -40 "$ios_log" >&2
  echo "The iOS app didn't build. The whole log is $ios_log" >&2
  exit 1
fi

if [ "$(git -C "$clone" rev-parse HEAD)" != "$commit" ] || ! git -C "$clone" diff --quiet HEAD; then
  echo "$clone changed during the check, so it doesn't count." >&2
  exit 1
fi

# CI looks for the mark once its Linux tests are done. If it ran for this commit before, that may
# have been too early.
earlier_run="$(gh run list --workflow ci.yml --commit "$commit" --event pull_request --limit 1 \
  --json databaseId --jq '.[].databaseId')"
git push "$@" origin "$commit:refs/heads/$branch"
gh api "repos/$repo/statuses/$commit" -f state=success -f context="macOS (local)" \
  -f description="Passed on Apple Silicon with $(xcodebuild -version | head -1)" >/dev/null
echo "Marked $(git rev-parse --short "$commit") as passed."

if [ -n "$earlier_run" ]; then
  result="$(gh run view "$earlier_run" --json status,conclusion --jq '.status + " " + .conclusion')"
  if [ "$result" != "completed success" ]; then
    if [ "${result%% *}" != completed ]; then
      gh run cancel "$earlier_run"
      gh run watch "$earlier_run" >/dev/null || true
    fi
    gh run rerun "$earlier_run"
    echo "Started CI again, so that it finds the mark."
  fi
fi
