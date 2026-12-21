#!/bin/sh
# Builds the Mac app for release and packs it into apple/build/Waymark-<version>.dmg.
# Usage: package.sh [--universal] <version>   (default: this Mac's architecture only)
set -eu
cd "$(dirname "$0")/../.."
UNIVERSAL=""
if [ "${1:-}" = "--universal" ]; then UNIVERSAL=1; shift; fi
VERSION="${1:?usage: package.sh [--universal] <version>}"
export PATH="$HOME/.cargo/bin:$PATH"

if [ -n "$UNIVERSAL" ]; then ARCHS="arm64 x86_64"; CORE="--universal"; else ARCHS="$(uname -m)"; CORE=""; fi

# The Swift package needs the core built before Xcode can even resolve it (apple/build is git-ignored).
apple/scripts/build-core.sh $CORE
(cd apple && xcodegen generate -q)
xcodebuild -project apple/Waymark.xcodeproj -scheme Waymark -configuration Release \
  -derivedDataPath apple/build/release -quiet \
  MARKETING_VERSION="$VERSION" ONLY_ACTIVE_ARCH=NO ARCHS="$ARCHS" WAYMARK_CORE_ARGS="$CORE" build
APP=apple/build/release/Build/Products/Release/Waymark.app

# The build copies this Mac's waymark-mcp; a universal release needs both.
if [ -n "$UNIVERSAL" ]; then
  for t in aarch64-apple-darwin x86_64-apple-darwin; do cargo build -q -p waymark-mcp --release --target "$t"; done
  lipo -create target/aarch64-apple-darwin/release/waymark-mcp target/x86_64-apple-darwin/release/waymark-mcp \
    -output "$APP/Contents/Helpers/waymark-mcp"
fi

# Ad-hoc signature (no Apple Developer account yet).
codesign --force --deep -s - "$APP"

STAGE=apple/build/dmg
rm -rf "$STAGE" && mkdir -p "$STAGE"
cp -R "$APP" "$STAGE/"
ln -s /Applications "$STAGE/Applications"
DMG="apple/build/Waymark-$VERSION.dmg"
rm -f "$DMG"
hdiutil create -quiet -volname Waymark -srcfolder "$STAGE" -format UDZO "$DMG"
rm -rf "$STAGE"
echo "$DMG"
