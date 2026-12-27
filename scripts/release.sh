#!/usr/bin/env bash
# Builds every download this computer can make, one after another, and puts them in dist/ with their checksums.
#
#   scripts/release.sh                         a Mac makes the Mac app, Linux the other three
#   scripts/release.sh linux windows           only these
#   MAC=host scripts/release.sh                on Linux, with a Mac that ssh can reach: all four
#
# `scripts/setup.sh` gets what each one needs. GitHub does all of this by itself for a new tag, see docs/RELEASING.md.
set -euo pipefail
cd "$(dirname "$0")/.."
targets=("$@")
if [ $# = 0 ]; then
  if [ "$(uname)" = Darwin ]; then targets=(mac); else targets=(linux windows android ${MAC:+mac}); fi
fi
. scripts/common.sh
rm -f dist/acomusic-"$version"-* dist/SHA256SUMS
for t in "${targets[@]}"; do
  echo "=== $t"
  # Each script picks its own build folder.
  env -u CARGO_TARGET_DIR -u ACOMUSIC_QUICK "scripts/build-$t.sh"
done
cd dist
if command -v sha256sum > /dev/null; then sum=(sha256sum); else sum=(shasum -a 256); fi
"${sum[@]}" acomusic-"$version"-* | tee SHA256SUMS
