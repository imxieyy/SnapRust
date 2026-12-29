#!/bin/bash
# Usage: [DMGBUILD=/path/to/dmgbuild] [SNAPRUST_APP=/path/to/SnapRust.app] \
#        ./scripts/package-dmg.sh [output-directory]
set -euo pipefail

fail() { echo "$*" >&2; exit 1; }
[[ "$(uname -s)" == Darwin ]] || fail "请在 macOS 上制作 DMG。"
[[ $# -le 1 ]] || fail "用法：$0 [输出目录]"
builder="${DMGBUILD:-dmgbuild}"
command -v "$builder" >/dev/null || fail "请安装 dmgbuild，或用 DMGBUILD 指定其路径。"

root="$(cd "$(dirname "$0")/.." && pwd -P)"
version="$(plutil -extract CFBundleShortVersionString raw "$root/scripts/Info.plist")"
build="$(plutil -extract CFBundleVersion raw "$root/scripts/Info.plist")"
name="SnapRust-$version-arm64.dmg"
destination="${1:-$root/dist}"
mkdir -p "$destination"
destination="$(cd "$destination" && pwd -P)"
output="$destination/$name"
[[ ! -e "$output" && ! -L "$output" ]] || fail "目标文件已存在，未覆盖：$output"

# Keep all intermediate files on the destination volume, outside Spotlight.
temp="$(mktemp -d "$destination/.snaprust-dmg.XXXXXXXX")"
stage="$temp/build.noindex"
mount="$stage/check"
image="$stage/$name"
cleanup() {
    local status=$?
    local registry=/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister
    # A failed attach or interrupted dmgbuild may leave a disk mounted.
    # Match its unique backing path, never the shared /Volumes/SnapRust name.
    if [[ $status -ne 0 ]]; then
        python3 - "$stage" <<'PY'
from pathlib import Path
import plistlib, subprocess, sys

stage = Path(sys.argv[1])
images = plistlib.loads(subprocess.check_output(["hdiutil", "info", "-plist"]))
for image in images["images"]:
    if Path(image.get("image-path", "")).parent == stage:
        subprocess.run(["diskutil", "eject", image["system-entities"][0]["dev-entry"]], check=True)
PY
    fi
    # Launch Services may remember a bundle even inside a .noindex folder.
    # Only unregister copies in this job's private stage, never SNAPRUST_APP.
    if [[ -x "$registry" ]]; then
        "$registry" -u "$stage/SnapRust.app" "$mount/SnapRust.app" >/dev/null 2>&1 || true
    fi
    rm -rf "$temp"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM HUP
mkdir "$stage"

app="${SNAPRUST_APP:-$stage/SnapRust.app}"
if [[ -z "${SNAPRUST_APP:-}" ]]; then
    "$root/scripts/package.sh" "$stage"
fi
[[ -d "$app" && ! -L "$app" && "${app##*/}" == SnapRust.app ]] || fail "无效的 SnapRust.app。"
contents="$app/Contents"
plist="$contents/Info.plist"
[[ "$(plutil -extract CFBundleIdentifier raw "$plist")" == local.snaprust.desktop ]] || fail "应用标识不匹配。"
[[ "$(plutil -extract CFBundleShortVersionString raw "$plist")" == "$version" ]] || fail "应用版本不匹配。"
[[ "$(plutil -extract CFBundleVersion raw "$plist")" == "$build" ]] || fail "应用构建号不匹配。"
[[ "$(lipo -archs "$contents/MacOS/SnapRust")" == arm64 ]] || fail "需要 arm64 应用。"
codesign --verify --deep --strict "$app"
for notice in LICENSE THIRD_PARTY_NOTICES.txt; do
    cmp "$root/$notice" "$contents/Resources/$notice"
done

# Only the disk icon is reduced. The signed app retains its full-size icon.
iconutil -c iconset "$contents/Resources/SnapRust.icns" -o "$stage/full.iconset"
mkdir "$stage/volume.iconset"
cp "$stage/full.iconset"/icon_{16x16,32x32,128x128}*.png \
    "$stage/full.iconset/icon_256x256.png" "$stage/volume.iconset/"
iconutil -c icns "$stage/volume.iconset" -o "$stage/volume.icns"
"$builder" -s "$root/scripts/dmg-settings.py" -D "app=$app" -D "icon=$stage/volume.icns" SnapRust "$image"

hdiutil verify -quiet "$image"
format="$(diskutil image info --plist "$image" | plutil -extract 'Image Format' raw -)"
[[ "$format" == ULMO ]] || fail "DMG 压缩格式不符合预期。"
diskutil image attach --readOnly --nobrowse --mountPoint "$mount" "$image" >/dev/null
[[ "$(readlink "$mount/Applications")" == /Applications ]] || fail "安装链接不正确。"
[[ -s "$mount/.DS_Store" && -s "$mount/.background.tiff" ]] || fail "安装窗口布局不完整。"
cmp "$stage/volume.icns" "$mount/.VolumeIcon.icns"
diff -qr "$contents" "$mount/SnapRust.app/Contents"
codesign --verify --deep --strict "$mount/SnapRust.app"
diskutil eject "$mount" >/dev/null

# Publishing via a hard link fails atomically if another build won the race.
ln "$image" "$destination/"
shasum -a 256 "$output"
