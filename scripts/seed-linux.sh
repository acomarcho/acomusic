#!/usr/bin/env bash
# Copy built dependencies from another checkout on this computer, once before the first Linux build.
set -euo pipefail
from=$(realpath "${1:?pass the path to a warm checkout}")
cd "$(dirname "$0")/.."
for file in app/Cargo.toml app/Cargo.lock; do
    cmp "$from/$file" "$file" || { echo "Different dependencies. Build normally." >&2; exit 1; }
done
src=$from/app/target/debug
dst=${CARGO_TARGET_DIR:-$PWD/app/target}/debug
# Cargo takes this same lock when building. Do not copy half-written files or mix two builds.
exec 9< "$src/.cargo-lock"
flock -n 9 || { echo "The source is busy." >&2; exit 1; }
mkdir -p "$(dirname "$dst")"
[[ ! -e "$dst" ]] || { echo "Already built here. Use cargo normally." >&2; exit 1; }
tmp=$(mktemp -d "$dst.XXXXXXXX")
trap 'rm -rf "$tmp"' EXIT
# Both local crates start with acomusic. Leave out their fingerprints, binaries, build.rs and Blood output.
# Never hard link: either checkout can rebuild in place.
rsync -a --exclude='*acomusic*' "$src"/{.fingerprint,build,deps} "$tmp/"
mv -T "$tmp" "$dst"
