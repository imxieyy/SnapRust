#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
binary=$(mktemp "${TMPDIR:-/tmp}/snaprust-pin-escape.XXXXXXXX")
trap 'unlink "$binary"' EXIT
xcrun clang -fobjc-arc -fblocks -mmacosx-version-min=14.0 -Wall -Wextra -Werror \
  -framework AppKit -framework Foundation -framework Carbon -framework CoreGraphics \
  -framework ImageIO -framework UniformTypeIdentifiers \
  tests/pin_escape.m native/macos/AnnotationFocus.m native/macos/desktop/PinController.m native/macos/desktop/PinView.m -o "$binary"
"$binary"
