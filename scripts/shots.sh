#!/usr/bin/env bash
# Renders every screen headlessly on this machine: [THEME=light] shots.sh OUT_DIR [WxH] [scene...]
set -euo pipefail
out=$1; size=${2:-1080x760}; shift $(( $# > 1 ? 2 : 1 ))
app="${CARGO_TARGET_DIR:-$(dirname "$0")/../app/target}/debug/acomusic" theme=${THEME:-dark}
scenes=("$@"); [ ${#scenes[@]} -gt 0 ] || mapfile -t scenes < <("$app" --list-scenes)
mkdir -p "$out"; out=$(realpath "$out")
for s in "${scenes[@]}"; do
  XDG_DATA_HOME="${ACOMUSIC_DATA:-$out/data}/$s-$size-$theme" timeout 50 "$app" --snap "$out/$s-$size-$theme.png" --theme "$theme" --scene "$s" --size "$size" --settle --realtime --at 2.5 >"$out/$s-$size-$theme.log" 2>&1 || echo "$s failed: $(tail -1 "$out/$s-$size-$theme.log")" &
done; wait
