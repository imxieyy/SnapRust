#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
binary=$(mktemp "${TMPDIR:-/tmp}/snaprust-scroll-controls.XXXXXXXX")
trap 'unlink "$binary"' EXIT
# The test includes the implementation so its private panels can be kept
# offscreen while the real layout, actions and lifecycle run.
xcrun clang -fblocks -fobjc-arc -mmacosx-version-min=14.0 -Wall -Wextra -Werror \
    -Wmissing-prototypes -framework AppKit -framework Carbon -framework QuartzCore \
    -framework CoreGraphics -framework Foundation tests/scroll_capture.m -o "$binary"
"$binary"
