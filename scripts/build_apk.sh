#!/bin/sh
# Build a signed, installable MW3rust ARM64 APK using CLI Android tools:
#   cargo -> aapt2 -> zipalign.py (16 KB alignment) -> apksigner
set -eu

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

VERSION_NAME="2.2.2"
VERSION_CODE="10"
ANDROID_JAR="${ANDROID_JAR:-$HOME/.cache/android-sdk/platform-35/android-35/android.jar}"
KEYSTORE="${MW3_KEYSTORE:-$HOME/.android/mw3rust.keystore}"
KEY_ALIAS="${MW3_KEY_ALIAS:-mw3rust}"
PASS_FILE="${MW3_KEYSTORE_PASS_FILE:-$HOME/.android/mw3rust.keystore.pass}"
MIN_SDK=24
TARGET_SDK=35

for tool in aapt2 apksigner cargo rustc python3 readelf; do
    command -v "$tool" >/dev/null 2>&1 || { echo "error: '$tool' not found in PATH" >&2; exit 1; }
done
[ -f "$ANDROID_JAR" ] || { echo "error: android.jar not found at $ANDROID_JAR (set ANDROID_JAR)" >&2; exit 1; }
[ -f "$KEYSTORE" ] || { echo "error: keystore not found at $KEYSTORE (set MW3_KEYSTORE)" >&2; exit 1; }
[ -f "$PASS_FILE" ] || { echo "error: keystore password file not found at $PASS_FILE" >&2; exit 1; }

BUILD="$ROOT/build/apk"
rm -rf "$BUILD"
mkdir -p "$BUILD" "$ROOT/dist"

# On Android/Termux the Rust host already is aarch64-linux-android. On desktop
# CI hosts (x86_64 Linux/macOS) explicitly cross-compile to Android ARM64 so a
# host-architecture .so is never packaged under lib/arm64-v8a.
HOST_TRIPLE="$(rustc -vV | awk '/^host: / { print $2 }')"
BUILD_TARGET="${MW3_TARGET:-}"
if [ -z "$BUILD_TARGET" ] && [ "$HOST_TRIPLE" != "aarch64-linux-android" ]; then
    BUILD_TARGET="aarch64-linux-android"
fi

if [ "${1:-}" != "--no-build" ]; then
    if [ -n "$BUILD_TARGET" ]; then
        echo "==> cargo build --release --lib --target $BUILD_TARGET"
        cargo build --release --lib --target "$BUILD_TARGET"
    else
        echo "==> cargo build --release --lib (aarch64-linux-android)"
        cargo build --release --lib
    fi
fi
if [ -n "$BUILD_TARGET" ]; then
    SO="$ROOT/target/$BUILD_TARGET/release/libmw3rust.so"
else
    SO="$ROOT/target/release/libmw3rust.so"
fi
[ -f "$SO" ] || { echo "error: $SO was not produced" >&2; exit 1; }
if ! readelf -h "$SO" | grep -q 'AArch64'; then
    echo "error: $SO is not an AArch64 ELF library; refusing to package it" >&2
    readelf -h "$SO" | grep -E 'Class:|Machine:' >&2 || true
    exit 1
fi

max_page="$(readelf -lW "$SO" | awk '/ LOAD / {print $NF}' | sort -u | tail -1)"
echo "==> libmw3rust.so size=$(stat -c %s "$SO") bytes, LOAD align=$max_page"

echo "==> aapt2 compile"
aapt2 compile --dir android/res -o "$BUILD/res.zip"

echo "==> aapt2 link"
# Package assets/models/*.obj + *.mtl into the APK assets/ directory so the
# native model loader can pick up real 3D models dropped in by the user.
ASSET_FLAGS=""
if [ -d "$ROOT/assets" ]; then
    ASSET_FLAGS="-A $ROOT/assets"
fi
aapt2 link \
    -o "$BUILD/base.apk" \
    -I "$ANDROID_JAR" \
    --manifest android/AndroidManifest.xml \
    -R "$BUILD/res.zip" \
    $ASSET_FLAGS \
    --min-sdk-version "$MIN_SDK" \
    --target-sdk-version "$TARGET_SDK" \
    --version-code "$VERSION_CODE" \
    --version-name "$VERSION_NAME" \
    --auto-add-overlay

echo "==> add native library + zipalign (16 KB .so alignment)"
python3 scripts/zipalign.py "$BUILD/base.apk" "$BUILD/aligned.apk" "arm64-v8a=$SO"

OUT="$ROOT/dist/MW3rust-v$VERSION_NAME.apk"
echo "==> apksigner sign"
apksigner sign \
    --ks "$KEYSTORE" \
    --ks-type PKCS12 \
    --ks-key-alias "$KEY_ALIAS" \
    --ks-pass "file:$PASS_FILE" \
    --alignment-preserved \
    --out "$OUT" \
    "$BUILD/aligned.apk"

echo "==> apksigner verify"
apksigner verify --verbose --print-certs "$OUT" | sed 's/^/    /'
echo "==> alignment"
python3 scripts/zipalign.py --verify-only "$OUT"
echo "==> badging"
aapt2 dump badging "$OUT" | grep -E "^(package|sdkVersion|targetSdkVersion|application-label|launchable-activity|native-code)" | sed 's/^/    /'

echo
echo "Built: $OUT ($(stat -c %s "$OUT") bytes)"
sha256sum "$OUT"
