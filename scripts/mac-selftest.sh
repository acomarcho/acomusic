#!/usr/bin/env bash
# Plays a source in the built Pulse.app (1% app volume, no focus) through play, pause, seek and the
# end, then prints the positions it logged. The app quits itself.
#
#   scripts/mac-selftest.sh NAME PATH_OR_URL [--close-at 1.5]
set -euo pipefail
name=${1:?usage: mac-selftest.sh NAME PATH_OR_URL [--close-at SECS]}; shift
: "${MAC:=macbook}"
ssh -o ConnectTimeout=10 -o ServerAliveInterval=10 -o ServerAliveCountMax=3 "$MAC" "zsh -s -- $(printf '%q ' "$name" "$@")" <<'R'
log=$HOME/pulse-build/out/$1.log media=$2; shift 2
rm -f $log
open -g -n -W --env RUNE_OPEN_INACTIVE=1 ~/pulse-build/out/Pulse.app --args --volume 0.01 --selftest $log --media "$media" "$@" &
opened=$!
for _ in {1..45}; do kill -0 $opened 2>/dev/null || break; sleep 1; done
cat $log
R
