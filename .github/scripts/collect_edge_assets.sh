#!/usr/bin/env bash
set -euo pipefail
shopt -s nullglob

edge_version="${EDGE_TAG#v}"
case "$RUNNER_OS" in
    Linux)
        assets=(target/release/picoforge_"$PACKAGE_VERSION"_*.AppImage)
        ;;
    macOS)
        assets=(target/"$BUILD_TARGET"/release/picoforge_"$PACKAGE_VERSION"_arm64.dmg)
        ;;
    Windows)
        release_dir="target/$BUILD_TARGET/release"
        assets=("$release_dir/"*"$PACKAGE_VERSION"*.msi "$release_dir/"*"$PACKAGE_VERSION"*-setup.exe)
        ;;
    *)
        echo "Unsupported Edge runner: $RUNNER_OS" >&2
        exit 1
        ;;
esac

if [[ ${#assets[@]} -eq 0 ]]; then
    echo "No Edge packages found for ${BUILD_TARGET:-$RUNNER_OS}." >&2
    exit 1
fi

mkdir -p dist
for asset in "${assets[@]}"; do
    filename="${asset##*/}"
    case "$filename" in
        *.msi) output="picoforge_${edge_version}_${BUILD_TARGET%%-*}.msi" ;;
        *-setup.exe) output="picoforge_${edge_version}_${BUILD_TARGET%%-*}-setup.exe" ;;
        *)
            asset_prefix="picoforge_${PACKAGE_VERSION}_"
            output="picoforge_${edge_version}_${filename#"$asset_prefix"}"
            ;;
    esac
    if [[ ! -s "$asset" || -e "dist/$output" ]]; then
        echo "Empty or duplicate Edge asset: $asset" >&2
        exit 1
    fi
    cp -- "$asset" "dist/$output"
done
