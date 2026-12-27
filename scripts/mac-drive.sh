#!/usr/bin/env bash
# Runs a script from scripts/mac/ in a `--features drive` build of acomusic.app on the Mac, with the
# player at volume 0, no focus taken and a throwaway data folder. Prints the log, and copies any
# window pictures to SHOTS. Fails when the log says TIMED OUT, WRONG or UNKNOWN COMMAND, when the app
# didn't get to the end of the script, or when it still runs after LIMIT seconds (70).
#
#   ACOMUSIC_QUICK=1 OUT=drive scripts/build-mac.sh --features drive
#   scripts/mac-drive.sh play
#   scripts/mac-drive.sh --parallel play repeat back
#   SHOTS=~/pictures scripts/mac-drive.sh shots dark
#   EMPTY=1 SHOTS=~/pictures scripts/mac-drive.sh blank light    starts without a library
set -euo pipefail
# These scripts only use their own player and library. Media keys go to whichever player
# macOS chooses, and two windows at the edge of the screen can stop each other drawing.
if [ "${1:-}" = --parallel ]; then
  shift
  [[ $# = 2 || $# = 3 ]] || { echo "choose two or three playback scripts" >&2; exit 2; }
  seen=" "
  for script in "$@"; do
    case $script in play|repeat|back|keep|queue) ;; *) echo "run $script alone" >&2; exit 2 ;; esac
    [[ $seen != *" $script "* ]] || { echo "repeated script: $script" >&2; exit 2; }
    seen+="$script "
  done
  jobs=()
  for script in "$@"; do
    ( "$0" "$script" | sed "s/^/[$script] /" ) &
    jobs+=("$!")
  done
  bad=0
  for job in "${jobs[@]}"; do wait "$job" || bad=1; done
  exit "$bad"
fi
cd "$(dirname "$0")/.."
name=${1:?usage: mac-drive.sh SCRIPT [THEME]} theme=${2:-dark}
: "${MAC:=macbook}" "${OUT:=drive}"
ssh_opts=(-o ConnectTimeout=10 -o ServerAliveInterval=10 -o ServerAliveCountMax=3)
bad=0
ssh "${ssh_opts[@]}" "$MAC" "zsh -s -- $OUT $name $theme ${LIMIT:-70} ${EMPTY:-0}" <<'R' || bad=$?
set -eu
out=$HOME/acomusic-build/$1 run=$HOME/acomusic-build/$1/run/$2-$3 songs=$HOME/acomusic-build/$1/src/app/fixtures/songs.json
rm -rf $run; mkdir -p $run/root/data/dev.acomusic.app
[[ $5 == 1 ]] || python3 - $songs $run/root/data/dev.acomusic.app/library.json <<'P'
import json, sys
songs = [dict(s, art=s["art"].split("=w")[0] + "=w544-h544-l90-rj") for s in json.load(open(sys.argv[1]))]
pick = lambda *ids: [s for i in ids for s in songs if s["id"] == i]
json.dump({"albums": [
    {"id": 1, "title": "Modal Soul", "songs": pick("0_M2JX-Olv8", "WL4C6Wjoe8Y", "Sww2K8e4Kdk")},
    {"id": 2, "title": "Late night", "songs": pick("YUyvAefa55o", "C8Uw5Pcuvs0")},
], "next_id": 3}, open(sys.argv[2], "w"))
P
cp -R $out/src/app/fixtures/folder $run/music
sed -e "s#SONGS#$songs#" -e "s#SCRIPTS#${songs/songs.json/scripts.json}#" -e "s#THEME#$3#g" -e "s#RUN#$run#g" -e "s#^shot #shot $run/#" $out/src/scripts/mac/$2.txt > $run/script.txt
# The app follows the system's dark setting; this is Apple's own switch to look light anyway.
look=(); [[ $3 == light ]] && look=(-NSRequiresAquaSystemAppearance YES)
open -g -n -W --env RUNE_OPEN_INACTIVE=1 --env RUNE_DIRS_ROOT=$run/root --stderr $run/stderr.txt $out/acomusic.app --args $look --drive $run/script.txt --log $run/log.txt > $run/open.txt 2>&1 &
app=$!
for _ in {1..$4}; do kill -0 $app 2>/dev/null || break; sleep 1; done
bad=0
if kill -0 $app 2>/dev/null; then echo "STILL RUNNING after $4 s"; bad=1; fi
cat $run/open.txt $run/log.txt; grep -v ApplePersistence $run/stderr.txt || true
# `open` doesn't tell how the app ended. The app may quit during the last wait.
last=$(grep -vE '^ *(#|$|wait )' $run/script.txt | tail -1)
if ! grep -qF "> $last" $run/log.txt; then echo "STOPPED before: $last"; bad=1; fi
if grep -qE "TIMED OUT|WRONG|UNKNOWN COMMAND|panicked" $run/log.txt $run/stderr.txt; then bad=1; fi
exit $bad
R
if [ -n "${SHOTS:-}" ]; then mkdir -p "$SHOTS"; scp -q "${ssh_opts[@]}" "$MAC:acomusic-build/$OUT/run/$name-$theme/*.png" "$SHOTS/"; fi
exit $bad
