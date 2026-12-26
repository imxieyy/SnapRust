#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
scratch=$(mktemp -d "${TMPDIR:-/tmp}/snaprust-inline-text.XXXXXXXX")
trap 'rm -rf "$scratch"' EXIT
xcrun clang -fblocks -fobjc-arc -mmacosx-version-min=14.0 -Wall -Wextra -Werror \
    -framework AppKit -framework Foundation -framework Carbon -framework QuartzCore \
    native/macos/AnnotationFocus.m native/macos/desktop/KeyChord.m \
    native/macos/InlineText.m tests/inline_text.m -o "$scratch/check"
HOME="$scratch" CFFIXED_USER_HOME="$scratch" TMPDIR="$scratch" "$scratch/check"
