#!/bin/sh
# Runs WaymarkPhone UI tests on a new iPhone 16 Pro / iOS 18.6 simulator, deleted afterwards.
# Usage: phone-test.sh [xcodebuild test options, e.g. -only-testing:WaymarkPhoneUITests/ReminderTests]
set -eu
# It makes its own simulator: a -destination here would also run on another one.
for a in "$@"; do case "$a" in -destination*) echo "phone-test.sh: no -destination, it picks its own simulator" >&2; exit 2;; esac; done
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
SIM=$(xcrun simctl create "waymark-test-$$" "iPhone 16 Pro" com.apple.CoreSimulator.SimRuntime.iOS-18-6)
trap 'xcrun simctl shutdown "$SIM" 2>/dev/null || true; xcrun simctl delete "$SIM"' EXIT
xcodebuild test -project "$ROOT/apple/Waymark.xcodeproj" -scheme WaymarkPhone -destination "id=$SIM" "$@"
