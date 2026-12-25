#!/usr/bin/env bash
# Builds acomusic.app on the Mac from this PC and brings the zip back to dist/.
#
#   scripts/build-mac.sh [more cargo flags, such as --features drive]
#
# MAC=macbook picks the ssh host. Everything there stays under ~/acomusic-build.
# OUT=out names the folder there, so a test build doesn't replace the real one.
set -euo pipefail
cd "$(dirname "$0")/.."
: "${MAC:=macbook}" "${OUT:=out}"
ssh_opts=(-o ConnectTimeout=10 -o ServerAliveInterval=5 -o ServerAliveCountMax=3)
mac() { ssh -n "${ssh_opts[@]}" "$MAC" "$@"; }
mac "mkdir -p ~/acomusic-build/$OUT/src"
# New dates for changed files only. With the dates from here, files of another worktree can look older than the last build.
rsync -a --no-times --checksum -e "ssh ${ssh_opts[*]}" --delete --exclude .git --exclude target --exclude .blood --exclude dist ./ "$MAC:acomusic-build/$OUT/src/"
# The build runs on its own there and writes "exit N" last, so a dropped connection doesn't hurt it.
mac "cd ~/acomusic-build/$OUT && nohup sh -c 'caffeinate -i zsh src/scripts/build-mac-remote.sh $OUT $*; echo exit \$?' > build.log 2>&1 &"
until last=$(mac "tail -1 ~/acomusic-build/$OUT/build.log") && [[ $last == exit* ]]; do sleep 5; done
mac "cat ~/acomusic-build/$OUT/build.log"
[[ $last == "exit 0" ]]
mkdir -p dist
scp -q "${ssh_opts[@]}" "$MAC:acomusic-build/$OUT/acomusic.app.zip" "dist/acomusic-$OUT.zip"
echo "dist/acomusic-$OUT.zip; on the Mac: ~/acomusic-build/$OUT/acomusic.app"
