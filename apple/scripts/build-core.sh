#!/bin/sh
# Builds the Rust core (crates/ffi) for Swift: apple/build/WaymarkCore.xcframework plus the
# generated bindings in apple/WaymarkKit/Sources/WaymarkKit/waymark_core_ffi.swift.
# Usage: build-core.sh [--universal] [--ios]
#   (default: this Mac's architecture only; --universal: both Mac architectures;
#    --ios: add iPhone device and Apple-silicon simulator slices)
set -eu
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
OUT="$ROOT/apple/build"
GEN="$OUT/generated"
SRC="$ROOT/apple/WaymarkKit/Sources/WaymarkKit"
cd "$ROOT"
# Match Package.swift / the app: macOS 15 or newer (C code like SQLite otherwise targets this Mac's OS).
export MACOSX_DEPLOYMENT_TARGET=15.0

UNIVERSAL="" IOS_TARGETS=""
for arg in "$@"; do
  case "$arg" in
    --universal) UNIVERSAL=1 ;;
    --ios) IOS_TARGETS="aarch64-apple-ios aarch64-apple-ios-sim" ;;
  esac
done
if [ -n "$UNIVERSAL" ]; then
  TARGETS="aarch64-apple-darwin x86_64-apple-darwin"
else
  TARGETS=$(rustc -vV | sed -n 's/^host: //p')
fi
# Check every target up front, so a missing one fails before any build.
for t in ${UNIVERSAL:+$TARGETS} $IOS_TARGETS; do
  rustup target list --installed | grep -qx "$t" || {
    echo "build-core: missing Rust target $t. Install it with: rustup target add $t" >&2
    exit 1
  }
done

LIBS=""
for t in $TARGETS; do
  cargo build -p waymark-ffi --release --target "$t" --lib
  LIBS="$LIBS target/$t/release/libwaymark_ffi.a"
done
for t in $IOS_TARGETS; do
  IPHONEOS_DEPLOYMENT_TARGET=18.0 cargo build -p waymark-ffi --release --target "$t" --lib
done

rm -rf "$OUT/WaymarkCore.xcframework" "$GEN" "$OUT/lib"
mkdir -p "$GEN" "$OUT/lib" "$OUT/headers"
# shellcheck disable=SC2086
lipo -create $LIBS -output "$OUT/lib/libwaymark_ffi.a"

FIRST=$(echo $TARGETS | cut -d' ' -f1)
cargo run -q -p waymark-ffi --features bindgen --bin uniffi-bindgen -- \
  generate --library "target/$FIRST/release/libwaymark_ffi.dylib" --language swift --out-dir "$GEN"

rm -rf "$OUT/headers"; mkdir -p "$OUT/headers"
cp "$GEN"/*.h "$OUT/headers/"
cp "$GEN/waymark_core_ffiFFI.modulemap" "$OUT/headers/module.modulemap"
# One -library per platform slice: the (lipo'd) Mac one, then each iOS target's.
set -- -library "$OUT/lib/libwaymark_ffi.a" -headers "$OUT/headers"
for t in $IOS_TARGETS; do
  set -- "$@" -library "target/$t/release/libwaymark_ffi.a" -headers "$OUT/headers"
done
xcodebuild -create-xcframework "$@" \
  -output "$OUT/WaymarkCore.xcframework" >/dev/null
# Copy only when it changed, so Xcode doesn't rebuild WaymarkKit on every app build.
cmp -s "$GEN/waymark_core_ffi.swift" "$SRC/waymark_core_ffi.swift" || cp "$GEN/waymark_core_ffi.swift" "$SRC/waymark_core_ffi.swift"
echo "build-core: $OUT/WaymarkCore.xcframework ($TARGETS${IOS_TARGETS:+ $IOS_TARGETS})"
