#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
binary=$(mktemp "${TMPDIR:-/tmp}/snaprust-ocr-region.XXXXXXXX")
trap 'unlink "$binary"' EXIT
xcrun clang -fblocks -fobjc-arc -mmacosx-version-min=14.0 -Wall -Wextra -Werror \
    -Wmissing-prototypes -framework AppKit -framework Carbon -framework QuartzCore \
    -framework CoreGraphics -framework Foundation native/macos/OCRSelection.m tests/ocr_region.m -o "$binary"
"$binary"
