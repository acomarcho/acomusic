#!/usr/bin/env bash
# Builds acomusic.app and a disk image of it, as dist/acomusic-VERSION-mac.dmg.
#
#   scripts/build-mac.sh [more cargo flags, such as --features drive]
#
# On a Mac it builds right there. Anywhere else MAC=host names one that ssh can reach, and the result comes back.
# Everything on the Mac stays under ~/acomusic-build. OUT=out names the folder there, so a test build doesn't replace
# the real one. `scripts/setup.sh mac` on the Mac gets what it needs.
set -euo pipefail
cd "$(dirname "$0")/.."
. scripts/common.sh
: "${OUT:=out}"
if [ "$(uname)" = Darwin ]; then
  mac() { sh -c "$*"; }
  to=$HOME/
  copy=(rsync -a)
else
  : "${MAC:?a Mac app needs a Mac. Name one that ssh can reach: MAC=host}"
  ssh_opts=(-o ConnectTimeout=10 -o ServerAliveInterval=5 -o ServerAliveCountMax=3)
  mac() { ssh -n "${ssh_opts[@]}" "$MAC" "$@"; }
  to=$MAC:
  copy=(rsync -a -e "ssh ${ssh_opts[*]}")
fi
mac "mkdir -p ~/acomusic-build/$OUT/src"
# New dates for changed files only. With the dates from here, files of another worktree can look older than the last build.
"${copy[@]}" --no-times --checksum --delete --exclude .git --exclude target --exclude .blood --exclude dist ./ "${to}acomusic-build/$OUT/src/"
# The build runs on its own there and writes "exit N" last, so a dropped connection doesn't hurt it.
mac "cd ~/acomusic-build/$OUT && nohup sh -c 'caffeinate -i zsh src/scripts/build-mac-remote.sh $OUT $*; echo exit \$?' > build.log 2>&1 &"
until last=$(mac "tail -1 ~/acomusic-build/$OUT/build.log") && [[ $last == exit* ]]; do sleep 5; done
mac "cat ~/acomusic-build/$OUT/build.log"
[[ $last == "exit 0" ]]
name=dist/acomusic-$version-mac.dmg
[ "$OUT" = out ] || name=dist/acomusic-$OUT.dmg
"${copy[@]}" "${to}acomusic-build/$OUT/acomusic.dmg" "$name"
echo "$name; on the Mac: ~/acomusic-build/$OUT/acomusic.app"
