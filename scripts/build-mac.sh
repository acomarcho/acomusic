#!/usr/bin/env bash
# Builds acomusic.app and a disk image of it, as dist/acomusic-VERSION-mac.dmg.
#
#   scripts/build-mac.sh [more cargo flags, such as --features drive]
#   ACOMUSIC_QUICK=1 OUT=drive scripts/build-mac.sh --features drive   test only, leaves the signed app on the Mac
#   WARM_FROM=drive   start a fresh quick OUT from another, idle quick build on the same Mac
#
# On a Mac it builds right there. Anywhere else MAC=host names one that ssh can reach, and the result comes back.
# Everything on the Mac stays under ~/acomusic-build. OUT=out names the folder there, so a test build doesn't replace
# the real one. `scripts/setup.sh mac` on the Mac gets what it needs.
set -euo pipefail
cd "$(dirname "$0")/.."
. scripts/common.sh
profile=release
if [ "${ACOMUSIC_QUICK:-}" = 1 ]; then profile=quick; : "${OUT:=drive}"; fi
: "${OUT:=out}"
: "${WARM_FROM:=-}"
[[ $WARM_FROM =~ ^[a-zA-Z0-9_-][a-zA-Z0-9_.-]*$ ]] || { echo "WARM_FROM needs a folder name" >&2; exit 1; }
if [ "$(uname)" = Darwin ]; then
  mac() { sh -c "$*"; }
  to=$HOME/
  mkdir -p "$HOME/acomusic-build/$OUT/src"
  copy=(rsync -a)
else
  : "${MAC:?a Mac app needs a Mac. Name one that ssh can reach: MAC=host}"
  ssh_opts=(-o ConnectTimeout=10 -o ServerAliveInterval=5 -o ServerAliveCountMax=3)
  mac() { ssh -n "${ssh_opts[@]}" "$MAC" "$@"; }
  to=$MAC:
  copy=(rsync -a --rsync-path="mkdir -p ~/acomusic-build/$OUT/src && rsync" -e "ssh ${ssh_opts[*]}")
fi
# New dates for changed files only. With the dates from here, files of another worktree can look older than the last build.
"${copy[@]}" --no-times --checksum --delete --exclude .git --exclude target --exclude .blood --exclude dist ./ "${to}acomusic-build/$OUT/src/"
# The build runs on its own there and writes "exit N" last, so a dropped connection doesn't hurt it.
# Wait on the Mac so a short build doesn't pay for another round trip and a five-second poll.
# A failed connection before launch must never report an earlier build as successful.
run=$$-$RANDOM
log=$(mac "cd ~/acomusic-build/$OUT || exit 1
  echo $run > build.log
  nohup sh -c 'caffeinate -i zsh src/scripts/build-mac-remote.sh $OUT $profile $WARM_FROM $*; echo exit \$?' >> build.log 2>&1 &
  wait
  cat build.log") || {
  while :; do
    sleep 5
    log=$(mac "cd ~/acomusic-build/$OUT && cat build.log") || { [ "$?" = 255 ] && continue; exit 1; }
    [[ ${log%%$'\n'*} == "$run" && ${log##*$'\n'} != exit* ]] || break
  done
}
[[ ${log%%$'\n'*} == "$run" ]] || { echo "Lost the Mac before the build started" >&2; exit 1; }
echo "${log#*$'\n'}"
[[ ${log##*$'\n'} == "exit 0" ]]
if [ "$profile" = quick ]; then
  echo "on the Mac: ~/acomusic-build/$OUT/acomusic.app"
  exit 0
fi
name=dist/acomusic-$version-mac.dmg
[ "$OUT" = out ] || name=dist/acomusic-$OUT.dmg
"${copy[@]}" "${to}acomusic-build/$OUT/acomusic.dmg" "$name"
echo "$name; on the Mac: ~/acomusic-build/$OUT/acomusic.app"
