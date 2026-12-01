#!/bin/bash
# Called by Xcode before compiling: builds the Rust static library for the
# device or simulator being targeted. Xcode's environment variables pick which.
set -euo pipefail

# Xcode starts scripts with a minimal PATH; add the usual Rust install location.
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"
if ! command -v cargo >/dev/null; then
  echo "error: Rust is not installed. Run: curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh"
  exit 1
fi

cd "$(dirname "$0")/.."

if [[ "${PLATFORM_NAME:-iphoneos}" == "iphonesimulator" ]]; then
  if [[ "${NATIVE_ARCH:-arm64}" == "x86_64" ]]; then TARGET=x86_64-apple-ios; else TARGET=aarch64-apple-ios-sim; fi
else
  TARGET=aarch64-apple-ios
fi
rustup target add "$TARGET" >/dev/null 2>&1 || true

if [[ "${CONFIGURATION:-Debug}" == "Release" ]]; then
  cargo build -p photo-editor-ios --release --target "$TARGET"
  OUT="target/$TARGET/release"
else
  # Optimised even in Debug: image processing is far too slow otherwise.
  cargo build -p photo-editor-ios --profile ios-dev --target "$TARGET"
  OUT="target/$TARGET/ios-dev"
fi

# Put the library where the Xcode project looks for it.
mkdir -p target/ios-lib
cp "$OUT/libphoto_editor_ios.a" target/ios-lib/libphoto_editor_ios.a
