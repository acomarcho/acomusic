#!/usr/bin/env bash
# Save a screenshot of the acomusic emulator: scripts/android-shot.sh out.png
set -euo pipefail
out=${1:?usage: android-shot.sh out.png}
"$(dirname "$0")/android-adb.sh" exec-out screencap -p > "$out"
file "$out" | grep -q 'PNG image' || { echo "no screenshot received" >&2; exit 1; }
