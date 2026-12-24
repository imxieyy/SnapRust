#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
binary=$(mktemp "${TMPDIR:-/tmp}/snaprust-frozen-surface.XXXXXXXX")
trap 'unlink "$binary"' EXIT
# frozen_surface.m includes Capture.m to test its private stream geometry.
# Discard the desktop capture and OCR entry points and callbacks into Rust.
xcrun clang -fblocks -fobjc-arc -mmacosx-version-min=14.0 -Wall -Wextra -Werror \
    -Wmissing-prototypes -Wl,-dead_strip -framework Foundation -framework CoreGraphics \
    -framework IOSurface -framework CoreVideo -framework AppKit -framework ScreenCaptureKit \
    tests/frozen_surface.m -o "$binary"
"$binary"
