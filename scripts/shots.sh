#!/usr/bin/env bash
# Renders every screen headlessly on this machine: shots.sh OUT_DIR [WxH] [scene...]
set -euo pipefail
out=$1; size=${2:-1080x760}; shift $(( $# > 1 ? 2 : 1 ))
app="$(dirname "$0")/../app/target/debug/acomusic"
scenes=("$@"); [ ${#scenes[@]} -gt 0 ] || scenes=(empty busy results playing now lyrics queue library album history add)
mkdir -p "$out"
for s in "${scenes[@]}"; do
  XDG_DATA_HOME="${ACOMUSIC_DATA:-$out/data}/$s-$size" timeout 50 "$app" --snap "$out/$s-$size.png" --scene "$s" --size "$size" --settle --realtime --at 2.5 >"$out/$s.log" 2>&1 || echo "$s failed: $(tail -1 "$out/$s.log")" &
done; wait
