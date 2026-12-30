#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
binary=$(mktemp "${TMPDIR:-/tmp}/snaprust-scroll-frames.XXXXXXXX")
trap 'unlink "$binary"' EXIT
xcrun clang -fblocks -fobjc-arc -mmacosx-version-min=14.0 -Wall -Wextra -Werror \
    -Wmissing-prototypes -framework Foundation -framework CoreGraphics -framework CoreMedia \
    -framework CoreVideo -framework ScreenCaptureKit -framework VideoToolbox \
    tests/scroll_frames.m -o "$binary"
"$binary"
