#!/usr/bin/env bash
# Run adb against the acomusic emulator on the Mac, never against another device.
# Example: scripts/android-adb.sh shell getprop ro.product.cpu.abi
set -euo pipefail
host=${ACOMUSIC_ANDROID_HOST:-macbook}
port=${ACOMUSIC_EMU_PORT:-5582}
printf -v args '%q ' "$@"
exec ssh "$host" "~/Library/Android/sdk/platform-tools/adb -s emulator-$port $args"
