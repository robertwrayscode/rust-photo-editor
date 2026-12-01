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

# Build one library per CPU architecture Xcode asks for (the simulator can want
# both Apple-silicon and Intel), then merge them into one file with lipo.
if [[ "${CONFIGURATION:-Debug}" == "Release" ]]; then PROFILE=release; else PROFILE=ios-dev; fi
# ios-dev: optimised even in Debug, because image processing is far too slow otherwise.

LIBS=()
for ARCH in ${ARCHS:-arm64}; do
  if [[ "${PLATFORM_NAME:-iphoneos}" == "iphonesimulator" ]]; then
    case "$ARCH" in
      x86_64) TARGET=x86_64-apple-ios ;;
      *) TARGET=aarch64-apple-ios-sim ;;
    esac
  else
    TARGET=aarch64-apple-ios
  fi
  rustup target add "$TARGET" >/dev/null 2>&1 || true
  cargo build -p photo-editor-ios --profile "$PROFILE" --target "$TARGET"
  LIBS+=("target/$TARGET/$PROFILE/libphoto_editor_ios.a")
done

# Put the (merged) library where the Xcode project looks for it.
mkdir -p target/ios-lib
if [[ ${#LIBS[@]} -gt 1 ]]; then
  lipo -create "${LIBS[@]}" -output target/ios-lib/libphoto_editor_ios.a
else
  cp "${LIBS[0]}" target/ios-lib/libphoto_editor_ios.a
fi
