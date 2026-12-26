#!/usr/bin/env bash
# Start (or stop) the headless arm64 Android emulator that acomusic is tested on.
# It runs on the Mac over ssh, because Blood only builds arm64 Android code.
#   scripts/android-emu.sh          start it if needed and wait until it has booted
#   scripts/android-emu.sh stop     shut it down
#   ACOMUSIC_EMU_PORT=5592 scripts/android-emu.sh    a second one, with a virtual phone of its own
# Everything it writes stays in ~/acomusic-build/android on the Mac.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
host=${ACOMUSIC_ANDROID_HOST:-macbook}
port=${ACOMUSIC_EMU_PORT:-5582}

if [ "${1:-start}" = stop ]; then
  exec "$here/android-adb.sh" emu kill
fi

ssh "$host" bash -s -- "$port" <<'MAC'
set -eu
port=$1
sdk=$HOME/Library/Android/sdk
root=$HOME/acomusic-build/android
name=acomusic; [ "$port" = 5582 ] || name=acomusic-$port
image=system-images/android-35/google_apis_playstore/arm64-v8a/
export ANDROID_HOME=$sdk ANDROID_SDK_ROOT=$sdk ANDROID_AVD_HOME=$root/avd
avd=$ANDROID_AVD_HOME/$name.avd
[ -d "$sdk/$image" ] || { echo "missing $sdk/$image" >&2; exit 1; }

if [ ! -f "$avd/config.ini" ]; then
  mkdir -p "$avd"
  printf 'avd.ini.encoding=UTF-8\npath=%s\ntarget=android-35\n' "$avd" > "$ANDROID_AVD_HOME/$name.ini"
  cat > "$avd/config.ini" <<INI
AvdId=$name
avd.ini.encoding=UTF-8
abi.type=arm64-v8a
hw.cpu.arch=arm64
hw.cpu.ncore=2
hw.ramSize=2048
vm.heapSize=336
disk.dataPartition.size=3G
hw.sdCard=no
hw.lcd.width=1080
hw.lcd.height=2400
hw.lcd.density=420
hw.keyboard=yes
hw.gpu.enabled=yes
hw.gpu.mode=auto
image.sysdir.1=$image
tag.id=google_apis_playstore
PlayStore.enabled=true
INI
fi

adb="$sdk/platform-tools/adb"
"$adb" start-server >/dev/null 2>&1
if ! "$adb" devices | grep -q "^emulator-$port"; then
  nohup "$sdk/emulator/emulator" -avd $name -port "$port" -no-window -no-audio -no-boot-anim \
    -no-snapshot -no-metrics -memory 2048 -gpu host \
    > "$root/emulator-$name.log" 2>&1 < /dev/null &
fi
for _ in $(seq 90); do
  if [ "$("$adb" -s "emulator-$port" shell getprop sys.boot_completed 2>/dev/null | tr -d '\r')" = 1 ]; then
    echo "emulator-$port ready: Android $("$adb" -s "emulator-$port" shell getprop ro.build.version.release), $("$adb" -s "emulator-$port" shell getprop ro.product.cpu.abi)"
    exit 0
  fi
  sleep 2
done
echo "emulator-$port did not boot; last log lines:" >&2
tail -20 "$root/emulator-$name.log" >&2
exit 1
MAC
