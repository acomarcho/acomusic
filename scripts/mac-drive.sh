#!/usr/bin/env bash
# Runs a script from scripts/mac/ in a `--features drive` build of acomusic.app on the Mac, with the
# player at volume 0, no focus taken and a throwaway data folder. Prints the log, and copies any
# window pictures to SHOTS.
#
#   OUT=drive scripts/build-mac.sh --features drive
#   scripts/mac-drive.sh play
#   SHOTS=~/pictures scripts/mac-drive.sh shots dark
#   EMPTY=1 SHOTS=~/pictures scripts/mac-drive.sh blank light    starts without a library
set -euo pipefail
cd "$(dirname "$0")/.."
name=${1:?usage: mac-drive.sh SCRIPT [THEME]} theme=${2:-dark}
: "${MAC:=macbook}" "${OUT:=drive}"
ssh_opts=(-o ConnectTimeout=10 -o ServerAliveInterval=10 -o ServerAliveCountMax=3)
ssh "${ssh_opts[@]}" "$MAC" "zsh -s -- $OUT $name $theme ${LIMIT:-70} ${EMPTY:-0}" <<'R'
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
sed -e "s#SONGS#$songs#" -e "s#THEME#$3#g" -e "s#RUN#$run#" -e "s#^shot #shot $run/#" $out/src/scripts/mac/$2.txt > $run/script.txt
# The app follows the system's dark setting; this is Apple's own switch to look light anyway.
look=(); [[ $3 == light ]] && look=(-NSRequiresAquaSystemAppearance YES)
open -g -n -W --env RUNE_OPEN_INACTIVE=1 --env RUNE_DIRS_ROOT=$run/root --stderr $run/stderr.txt $out/acomusic.app --args $look --drive $run/script.txt --log $run/log.txt &
app=$!
for _ in {1..$4}; do kill -0 $app 2>/dev/null || break; sleep 1; done
kill -0 $app 2>/dev/null && echo "STILL RUNNING after $4 s"
cat $run/log.txt; grep -v ApplePersistence $run/stderr.txt || true
R
if [ -n "${SHOTS:-}" ]; then mkdir -p "$SHOTS"; scp -q "${ssh_opts[@]}" "$MAC:acomusic-build/$OUT/run/$name-$theme/*.png" "$SHOTS/"; fi
