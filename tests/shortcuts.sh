#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
binary=$(mktemp "${TMPDIR:-/tmp}/snaprust-shortcuts.XXXXXXXX")
trap 'unlink "$binary"' EXIT
# Link the production code against in-memory Carbon substitutes.
xcrun clang -fobjc-arc -fblocks -fno-modules -mmacosx-version-min=14.0 -Wall -Wextra -Werror \
  -DRegisterEventHotKey=TestRegisterKey -DUnregisterEventHotKey=TestUnregisterKey \
  -DInstallEventHandler=TestInstallHandler -DRemoveEventHandler=TestRemoveHandler \
  -DCopySymbolicHotKeys=TestCopySystemKeys -DGetApplicationEventTarget=TestTarget \
  -framework AppKit -framework Foundation -framework Carbon \
  tests/shortcuts.m native/macos/desktop/Shortcuts.m native/macos/desktop/KeyChord.m -o "$binary"
if xcrun nm -u "$binary" | grep -Eq '_(RegisterEventHotKey|UnregisterEventHotKey|InstallEventHandler|CopySymbolicHotKeys)$'; then
  echo "Refusing to run a test linked to the real hotkey registry" >&2
  exit 1
fi
"$binary"
