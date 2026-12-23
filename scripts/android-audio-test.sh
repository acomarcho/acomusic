#!/usr/bin/env bash
# Checks the test app's player in the emulator by tapping its buttons: play, position, duration,
# seek, pause, resume and end of track, from the https link and from the saved file.
set -uo pipefail
adb=$(cd "$(dirname "$0")" && pwd)/android-adb.sh
fails=0
tap() { "$adb" shell input tap "$1" "$2"; }
link() { "$adb" shell am start -a android.intent.action.VIEW -d "spike://$1" >/dev/null 2>&1; }
last() { "$adb" logcat -d -s Rune | grep -E 'spike: (Loading|Ready|Playing|Ended|Failed)' | tail -1 | sed 's/.*spike: //' | tr -d '\r'; }
check() { # name, awk condition on: s = state, t = position, d = duration
  local line; line=$(last)
  if echo "$line" | awk "{ s = \$1; t = \$2; d = \$4; exit !($2) }"; then echo "ok    $1  [$line]"
  else echo "FAIL  $1  [$line]"; fails=$((fails + 1)); fi
}

"$adb" shell am force-stop dev.pulse.spike
"$adb" shell am start -W -n dev.pulse.spike/dev.rune.RuneActivity >/dev/null
sleep 2
tap 336 517   # Save file
sleep 4
for source in url file; do
  "$adb" logcat -c
  if [ $source = url ]; then tap 156 665; else tap 382 665; fi
  sleep 6
  check "$source plays, position moves" 's == "Playing" && t > 2 && t < 7'
  check "$source knows the duration" 'd > 236 && d < 237'
  "$adb" shell dumpsys media.audio_flinger > "${TMPDIR:-$HOME/bloodtube-work/scratch}/flinger.txt"
  tap 456 812 # Seek to 60
  sleep 3
  check "$source seeks" 's == "Playing" && t > 61 && t < 65'
  tap 183 812 # Play / pause
  sleep 2; paused=$(last | awk '{ print $2 }'); sleep 2
  check "$source pauses" "s == \"Ready\" && t == $paused"
  tap 183 812
  sleep 3
  check "$source resumes" "s == \"Playing\" && t > $paused + 1"
  link seek/232
  sleep 7
  check "$source ends" 's == "Ended" && t > 236'
done
echo "$fails failed"
exit $((fails > 0))
