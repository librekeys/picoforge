#!/bin/bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright (C) 2026 PicoForge contributors
set -euo pipefail

bundle="${1:?Usage: smoke_macos.sh <application bundle>}"
bundle="$(cd "$bundle" && pwd)"
work_dir="$(mktemp -d "${TMPDIR:-/tmp}/picoforge-smoke.XXXXXX")"
app_pid=""
trap '
    if test -n "$app_pid" && kill -0 "$app_pid" 2>/dev/null; then
        kill "$app_pid"
        wait "$app_pid" || true
    fi
    rm -rf "$work_dir"
' EXIT
metal_status=0
xcrun swift -module-cache-path "$work_dir/swift-cache" -e \
    'import Metal; import Darwin; exit(MTLCreateSystemDefaultDevice() == nil ? 77 : 0)' || metal_status=$?
if test "$metal_status" -eq 77 && test "${CI:-}" = true; then
    echo "::notice::GUI launch check skipped: this runner has no Metal device; bundle validation passed"
    exit 0
fi
if test "$metal_status" -ne 0; then
    echo "GUI launch check requires a Metal device and a graphical macOS session" >&2
    exit 1
fi
cd "$work_dir"
PICOFORGE_UI_SMOKE_TEST=1 RUST_BACKTRACE="${RUST_BACKTRACE:-1}" "$bundle/Contents/MacOS/picoforge" > launch.log 2>&1 &
app_pid=$!
for ((attempt=0; attempt<30; attempt++)); do
    if ! kill -0 "$app_pid" 2>/dev/null; then
        cat launch.log >&2
        echo "Packaged application exited before opening its window" >&2
        exit 1
    fi
    if grep -Fq 'PicoForge window opened' launch.log && awk '
        /PicoForge page content bounds:/ {
            if ($(NF - 1) >= 160 && $NF > 0) rendered = 1
        }
        END { exit !rendered }
    ' launch.log; then
        sleep 1
        if ! kill -0 "$app_pid" 2>/dev/null; then cat launch.log >&2; exit 1; fi
        echo "Packaged application opened its window and rendered page content outside the source tree"
        exit 0
    fi
    sleep 1
done
cat launch.log >&2
echo "Packaged application did not render readable page content within 30 seconds" >&2
exit 1
