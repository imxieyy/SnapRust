#!/bin/sh
# Exercise the hidden panel with in-memory stores. Never install a hotkey handler.
set -eu
cd "$(dirname "$0")/.."
scratch=$(mktemp -d "${TMPDIR:-/tmp}/snaprust-settings.XXXXXXXX")
trap 'rm -rf "$scratch"' EXIT
xcrun clang -fblocks -fobjc-arc -mmacosx-version-min=14.0 -Wall -Wextra -Werror \
  -framework AppKit -framework Foundation -framework Carbon \
  native/macos/desktop/KeyChord.m native/macos/desktop/ShortcutList.m native/macos/desktop/Shortcuts.m \
  native/macos/desktop/ShortcutSettings.m tests/shortcut_settings.m \
  -o "$scratch/check"
HOME="$scratch" CFFIXED_USER_HOME="$scratch" TMPDIR="$scratch" "$scratch/check"
