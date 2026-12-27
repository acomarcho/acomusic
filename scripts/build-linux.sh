#!/usr/bin/env bash
# Builds acomusic for Linux on this machine, as dist/acomusic-VERSION-linux-ARCH.tar.gz.
#
#   scripts/build-linux.sh [more cargo flags]
#
# It runs on systems with the same or a newer glibc than the one it was built on, so build on an old one.
set -euo pipefail
cd "$(dirname "$0")/.."
. scripts/common.sh
export RUSTFLAGS="$(short_paths)"
(cd core && blood pkg fetch)
cargo rustc --locked --release --no-default-features --bin acomusic --manifest-path app/Cargo.toml "$@"

name=acomusic-$version-linux-$(uname -m)
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
share=$tmp/$name/share
install -D "$CARGO_TARGET_DIR/release/acomusic" "$tmp/$name/bin/acomusic"
install -Dm644 packaging/acomusic.desktop "$share/applications/acomusic.desktop"
install -Dm644 app/icon.svg "$share/icons/hicolor/scalable/apps/acomusic.svg"
install -Dm644 LICENSE "$share/licenses/acomusic/LICENSE"
install -Dm644 app/romanize/data/NOTICE "$share/licenses/acomusic/NOTICE"
tar -C "$tmp" --owner=0 --group=0 -czf "dist/$name.tar.gz" "$name"
echo "needs glibc $(objdump -T "$CARGO_TARGET_DIR/release/acomusic" | grep -o 'GLIBC_[0-9.]*' | sort -uV | tail -1 | cut -d_ -f2) or newer"
wc -c "dist/$name.tar.gz"
