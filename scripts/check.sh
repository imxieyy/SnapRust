#!/bin/bash
# The visual pass renders synthetic screenshots and default settings in
# hidden windows. It never registers global shortcuts or reads user settings.
set -euo pipefail
cd "$(dirname "$0")/.."
case "${1:-}" in
  ""|--visual|--core) ;;
  *) echo "usage: $0 [--visual|--core]" >&2; exit 2 ;;
esac

if [[ "${1:-}" == --core ]]; then
    cargo fmt -p snaprust-core --check
    cargo test -p snaprust-core --locked
    cargo clippy -p snaprust-core --locked --all-targets -- -D warnings
    exit 0
fi
if [[ "$(uname -s)" != Darwin ]]; then
    echo "For core-only checks run ./scripts/check.sh --core. On Windows use scripts/check-windows.ps1." >&2
    exit 2
fi

cargo fmt --all --check
cargo test --workspace --locked --all-features
cargo clippy --workspace --locked --all-targets --all-features -- -D warnings

for source in native/macos/*.m native/macos/desktop/*.m; do
    xcrun clang -fobjc-arc -fblocks -mmacosx-version-min=14.0 -fsyntax-only \
        -Wall -Wextra -Werror -Wmissing-prototypes "$source"
done
swiftc -typecheck -warnings-as-errors scripts/icon.swift
./tests/frozen_surface.sh
./tests/pin_escape.sh
./tests/inline_text.sh
./tests/ocr_selection.sh
./tests/ocr_region.sh
./tests/scroll_capture.sh
./tests/scroll_frames.sh
./tests/ocr_layout.sh
./tests/shortcuts.sh
./tests/shortcut_settings.sh

if [[ "${1:-}" == --visual ]]; then
    cargo run -p snaprust --locked --features visual-test -- --render-samples
fi
