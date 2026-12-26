#!/usr/bin/env bash
# Renders every screen headlessly on this machine: [THEME=light] [WINDOW=tray] shots.sh OUT_DIR [WxH] [scene...]
set -euo pipefail
out=$1; size=${2:-1080x760}; shift $(( $# > 1 ? 2 : 1 ))
app="${CARGO_TARGET_DIR:-$(dirname "$0")/../app/target}/debug/acomusic" theme=${THEME:-dark}
scenes=("$@")
if [ ${#scenes[@]} -eq 0 ]; then list=$("$app" --list-scenes); mapfile -t scenes <<< "$list"; fi
mkdir -p "$out"; out=$(realpath "$out"); jobs=()
for s in "${scenes[@]}"; do
  { XDG_DATA_HOME="$out/data/$s-$size-$theme" timeout 50 "$app" --snap "$out/$s-$size-$theme.png" --theme "$theme" --scene "$s" ${WINDOW:+--window "$WINDOW"} --size "$size" --settle --realtime --at 2.5 >"$out/$s-$size-$theme.log" 2>&1 || { echo "$s failed: $(tail -1 "$out/$s-$size-$theme.log")"; false; }; } &
  jobs+=($!)
done
bad=0; for j in "${jobs[@]}"; do wait "$j" || bad=1; done; exit $bad
