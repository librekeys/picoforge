#!/bin/bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright (C) 2026 PicoForge contributors
set -euo pipefail

build_target="${1:?Usage: package_macos.sh <Rust target>}"
case "$build_target" in
    aarch64-apple-darwin) app_arch=arm64 ;;
    x86_64-apple-darwin) app_arch=x86_64 ;;
    *) echo "Unsupported macOS target: $build_target" >&2; exit 1 ;;
esac
repo_dir="$(cd "$(dirname "$0")/../.." && pwd)"
target_dir="${CARGO_TARGET_DIR:-$repo_dir/target}"
if [[ "$target_dir" != /* ]]; then target_dir="$repo_dir/$target_dir"; fi
release_dir="$target_dir/$build_target/release"
binary="$release_dir/picoforge"
version="$(python3 -c 'import sys,tomllib; print(tomllib.load(open(sys.argv[1], "rb"))["package"]["version"])' "$repo_dir/Cargo.toml")"
test "$(lipo -archs "$binary")" = "$app_arch"
minimum_os="$(xcrun vtool -show-build "$binary" | awk '
    $1 == "cmd" { command = $2 }
    command == "LC_BUILD_VERSION" && $1 == "minos" { minimum = $2 }
    command == "LC_VERSION_MIN_MACOSX" && $1 == "version" { minimum = $2 }
    END { print minimum }
')"
if test -z "$minimum_os"; then
    echo "Cannot determine minimum macOS version from $binary" >&2
    exit 1
fi

stage_dir="$(mktemp -d "${TMPDIR:-/tmp}/picoforge-package.XXXXXX")"
mounted=false
cleanup() {
    if $mounted; then hdiutil detach "$stage_dir/mount" -quiet; fi
    rm -rf "$stage_dir"
}
trap 'cleanup' EXIT
bundle="$stage_dir/image/picoforge.app"
mkdir -p "$bundle/Contents/MacOS" "$bundle/Contents/Resources"
ditto "$binary" "$bundle/Contents/MacOS/picoforge"
ditto "$repo_dir/static/appIcons/icon.icns" "$bundle/Contents/Resources/icon.icns"
ditto "$repo_dir/Info.plist" "$bundle/Contents/Info.plist"
/usr/libexec/PlistBuddy -c "Add :CFBundleShortVersionString string $version" "$bundle/Contents/Info.plist"
/usr/libexec/PlistBuddy -c "Add :CFBundleVersion string $version" "$bundle/Contents/Info.plist"
/usr/libexec/PlistBuddy -c "Add :LSMinimumSystemVersion string $minimum_os" "$bundle/Contents/Info.plist"
plutil -lint "$bundle/Contents/Info.plist"
codesign --force --sign - "$bundle"
codesign --verify --deep --strict --verbose=2 "$bundle"
ln -s /Applications "$stage_dir/image/Applications"

dmg="$release_dir/picoforge_${version}_${app_arch}.dmg"
hdiutil create -volname PicoForge -srcfolder "$stage_dir/image" -ov -format UDZO "$dmg"
mkdir "$stage_dir/mount"
hdiutil attach -readonly -nobrowse -mountpoint "$stage_dir/mount" "$dmg"
mounted=true
ditto "$stage_dir/mount/picoforge.app" "$stage_dir/installed/picoforge.app"
codesign --verify --deep --strict --verbose=2 "$stage_dir/installed/picoforge.app"
test "$(/usr/libexec/PlistBuddy -c 'Print :CFBundleVersion' "$stage_dir/installed/picoforge.app/Contents/Info.plist")" = "$version"
"$repo_dir/.github/scripts/smoke_macos.sh" "$stage_dir/installed/picoforge.app"
