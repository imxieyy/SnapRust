#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
binary=$(mktemp "${TMPDIR:-/tmp}/snaprust-ocr-selection.XXXXXXXX")
trap 'unlink "$binary"' EXIT
xcrun clang -fblocks -fobjc-arc -mmacosx-version-min=14.0 -Wall -Wextra -Werror \
    -framework AppKit -framework Foundation -framework UniformTypeIdentifiers \
    native/macos/Dialogs.m tests/ocr_selection.m -o "$binary"
"$binary"
