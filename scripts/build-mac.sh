#!/usr/bin/env bash
# Builds Pulse.app on the Mac from this PC and brings the zip back to dist/.
#
#   scripts/build-mac.sh [cargo flags, such as --features drive]
#
# MAC=macbook picks the ssh host. Everything there stays under ~/pulse-build.
# OUT=out names the folder there, so a test build doesn't replace the real one.
set -euo pipefail
cd "$(dirname "$0")/.."
: "${MAC:=macbook}" "${OUT:=out}"
# Without keepalives a dropped connection leaves ssh waiting forever.
ssh_opts=(-o ConnectTimeout=10 -o ServerAliveInterval=10 -o ServerAliveCountMax=3)
ssh "${ssh_opts[@]}" "$MAC" "mkdir -p ~/pulse-build/$OUT/src"
rsync -a -e "ssh ${ssh_opts[*]}" --delete --exclude .git --exclude target --exclude .blood --exclude dist ./ "$MAC:pulse-build/$OUT/src/"
ssh "${ssh_opts[@]}" "$MAC" "caffeinate -i zsh -s -- $(printf '%q ' "$OUT" "$@")" < scripts/build-mac-remote.sh
mkdir -p dist
scp -q "${ssh_opts[@]}" "$MAC:pulse-build/$OUT/Pulse.app.zip" "dist/Pulse-$OUT.zip"
echo "dist/Pulse-$OUT.zip; on the Mac: ~/pulse-build/$OUT/Pulse.app"
