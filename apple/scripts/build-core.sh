#!/bin/sh
# Builds the Rust core (crates/ffi) for Swift: apple/build/WaymarkCore.xcframework plus the
# generated bindings in apple/WaymarkKit/Sources/WaymarkKit/waymark_core_ffi.swift.
# Usage: build-core.sh [--universal]   (default: this Mac's architecture only)
set -eu
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
OUT="$ROOT/apple/build"
GEN="$OUT/generated"
SRC="$ROOT/apple/WaymarkKit/Sources/WaymarkKit"
cd "$ROOT"
# Match Package.swift / the app: macOS 15 or newer (C code like SQLite otherwise targets this Mac's OS).
export MACOSX_DEPLOYMENT_TARGET=15.0

if [ "${1:-}" = "--universal" ]; then
  TARGETS="aarch64-apple-darwin x86_64-apple-darwin"
  for t in $TARGETS; do
    rustup target list --installed | grep -qx "$t" || {
      echo "build-core: missing Rust target $t. Install it with: rustup target add $t" >&2
      exit 1
    }
  done
else
  TARGETS=$(rustc -vV | sed -n 's/^host: //p')
fi

LIBS=""
for t in $TARGETS; do
  cargo build -p waymark-ffi --release --target "$t" --lib
  LIBS="$LIBS target/$t/release/libwaymark_ffi.a"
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
xcodebuild -create-xcframework -library "$OUT/lib/libwaymark_ffi.a" -headers "$OUT/headers" \
  -output "$OUT/WaymarkCore.xcframework" >/dev/null
# Copy only when it changed, so Xcode doesn't rebuild WaymarkKit on every app build.
cmp -s "$GEN/waymark_core_ffi.swift" "$SRC/waymark_core_ffi.swift" || cp "$GEN/waymark_core_ffi.swift" "$SRC/waymark_core_ffi.swift"
echo "build-core: $OUT/WaymarkCore.xcframework ($TARGETS)"
