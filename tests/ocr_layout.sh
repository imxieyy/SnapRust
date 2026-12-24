#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
binary=$(mktemp "${TMPDIR:-/tmp}/snaprust-ocr-layout.XXXXXXXX")
trap 'unlink "$binary"' EXIT
xcrun clang -fblocks -fobjc-arc -mmacosx-version-min=14.0 -Wall -Wextra -Werror \
    -Wmissing-prototypes -framework Foundation -framework CoreGraphics -framework CoreText \
    -framework CoreVideo -framework Vision -DSR_REQUIRE_WORKER native/macos/Vision.m native/macos/VisionWorker.m native/macos/Text.m tests/ocr_layout.m -o "$binary"
"$binary"

# The transport fixture includes the worker implementation to test its
# private functions. Do not link another copy into this executable.
xcrun clang -fblocks -fobjc-arc -mmacosx-version-min=14.0 -Wall -Wextra -Werror \
    -Wmissing-prototypes -framework Foundation -framework CoreGraphics \
    -framework CoreVideo -framework Vision tests/ocr_pixels.m -o "$binary"
"$binary"
