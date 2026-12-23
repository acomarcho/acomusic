#!/usr/bin/env bash
# Opens the built Pulse.app on the Mac without taking focus, has it picture its own window, and
# copies the PNG here. The app quits itself after about 4 seconds.
#
#   scripts/mac-shot.sh out.png [app arguments, such as --media ~/pulse-build/test/short.m4a]
set -euo pipefail
out=${1:?usage: mac-shot.sh out.png [app arguments]}; shift
: "${MAC:=macbook}"
ssh_opts=(-o ConnectTimeout=10 -o ServerAliveInterval=10 -o ServerAliveCountMax=3)
ssh "${ssh_opts[@]}" "$MAC" "zsh -s -- $(printf '%q ' "$@")" <<'R'
shot=$HOME/pulse-build/out/shot.png
rm -f $shot $shot.txt
open -g -n --env RUNE_OPEN_INACTIVE=1 ~/pulse-build/out/Pulse.app --args --shot $shot "$@"
for _ in {1..60}; do [[ -s $shot.txt ]] && break; sleep 0.25; done
cat $shot.txt
[[ -s $shot ]]
R
scp -q "${ssh_opts[@]}" "$MAC:pulse-build/out/shot.png" "$out"
echo "$out"
