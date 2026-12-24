#!/bin/sh
# Run only the hidden AppKit panel with in-memory binding stores.
set -eu
cd "$(dirname "$0")/.."
scratch=$(mktemp -d "${TMPDIR:-/tmp}/snaprust-settings.XXXXXXXX")
trap 'rm -rf "$scratch"' EXIT
xcrun clang -fblocks -fobjc-arc -mmacosx-version-min=14.0 -Wall -Wextra -Werror \
  -framework AppKit -framework Foundation -framework Carbon \
  native/macos/desktop/KeyChord.m native/macos/desktop/ShortcutSettings.m tests/shortcut_settings.m \
  -o "$scratch/check"
HOME="$scratch" CFFIXED_USER_HOME="$scratch" TMPDIR="$scratch" "$scratch/check"
