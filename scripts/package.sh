#!/bin/bash
# Build and sign locally. Do not install the bundle or change macOS permissions.
set -euo pipefail
cd "$(dirname "$0")/.."

if [[ "$(uname -s)" != Darwin ]]; then
    echo "This script builds a macOS application bundle. On Windows use scripts/check-windows.ps1." >&2
    exit 2
fi
target_dir="${CARGO_TARGET_DIR:-target}"
destination="${1:-dist}"
output="$destination/SnapRust.app"
identity="${SNAPRUST_SIGN_IDENTITY:--}"
notices=(LICENSE THIRD_PARTY_NOTICES.txt)

build_release() {
    # Strip removes symbols, but Rust source locations can still contain the
    # developer's home directory. Encoded flags keep paths with spaces intact.
    local sep=$'\x1f' flags="${CARGO_ENCODED_RUSTFLAGS:-}" flag
    if [[ -z "${CARGO_ENCODED_RUSTFLAGS+x}" && -n "${RUSTFLAGS:-}" ]]; then
        local -a extra
        read -r -a extra <<< "$RUSTFLAGS"
        for flag in "${extra[@]}"; do
            flags+="${flags:+$sep}$flag"
        done
    fi
    # rustc uses the last matching prefix. Prefer specific directories.
    for flag in "$HOME=/home" "$PWD=/snaprust" "${CARGO_HOME:-$HOME/.cargo}=/cargo"; do
        flags+="${flags:+$sep}--remap-path-prefix=$flag"
    done
    CARGO_ENCODED_RUSTFLAGS="$flags" cargo build -p snaprust --locked --release
}

check_destination() {
    if [[ -L "$output" ]]; then
        echo "目标路径是符号链接，未覆盖。" >&2
        exit 1
    fi
    if [[ -e "$output" ]]; then
        local installed_id
        installed_id="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$output/Contents/Info.plist")"
        if [[ "$installed_id" != local.snaprust.desktop ]]; then
            echo "目标位置已有其他应用，未覆盖。" >&2
            exit 1
        fi
    fi
}

build_bundle() {
    local contents="$stage/SnapRust.app/Contents"
    mkdir -p "$contents/MacOS" "$contents/Resources"
    swift scripts/icon.swift "$stage/SnapRust.iconset"
    iconutil -c icns "$stage/SnapRust.iconset" -o "$contents/Resources/SnapRust.icns"
    install -m 755 "$target_dir/release/snaprust" "$contents/MacOS/SnapRust"
    install -m 644 scripts/Info.plist "$contents/Info.plist"
    install -m 644 "${notices[@]}" "$contents/Resources/"
    plutil -lint "$contents/Info.plist"
    codesign --force --sign "$identity" "$stage/SnapRust.app"
    codesign --verify --strict "$stage/SnapRust.app"
}

# Stage on the destination volume so publication uses a rename. If interrupted
# between renames, restore the previous bundle. Never delete the sole copy.
cleanup() {
    if [[ -d "$stage/old.app" && ! -e "$output" ]]; then
        mv "$stage/old.app" "$output" || return 1
    fi
    rm -rf "$stage"
}

check_destination
for notice in "${notices[@]}"; do
    if [[ ! -f "$notice" || ! -s "$notice" ]]; then
        echo "许可文件 $notice 缺失或为空，请恢复后重新打包。" >&2
        exit 1
    fi
done
build_release
mkdir -p "$destination"
stage="$(mktemp -d "$destination/.snaprust-build.XXXXXX")"
trap cleanup EXIT
build_bundle
check_destination
if [[ -d "$output" ]]; then
    mv "$output" "$stage/old.app"
fi
mv "$stage/SnapRust.app" "$output"
echo "$output"
