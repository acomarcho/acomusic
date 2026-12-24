#!/usr/bin/env bash
# Copy an APK to the Mac, install it in the acomusic emulator and open it:
#   scripts/android-install.sh app.apk package/activity
set -euo pipefail
apk=${1:?usage: android-install.sh app.apk package/activity}
here=$(cd "$(dirname "$0")" && pwd)
host=${ACOMUSIC_ANDROID_HOST:-macbook}
scp -q "$apk" "$host:acomusic-build/android/app.apk"
"$here/android-adb.sh" install -r acomusic-build/android/app.apk
"$here/android-adb.sh" shell am start -W -n "$2"
