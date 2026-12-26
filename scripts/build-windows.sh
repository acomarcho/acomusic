#!/usr/bin/env bash
# Builds acomusic for Windows (64-bit Intel and AMD) on Linux, as two files in dist/:
#   acomusic-VERSION-windows-portable.exe   the app as one file
#   acomusic-VERSION-windows-setup.exe      an installer with the same app, when makensis (NSIS) is there
#
#   scripts/build-windows.sh [more cargo flags]
#
# `scripts/setup.sh windows` gets what it needs. SDK=folder uses Microsoft's libraries from somewhere else.
set -euo pipefail
cd "$(dirname "$0")/.."
. scripts/common.sh
sdk=$(realpath "${SDK:-$work/windows-sdk}")
[ -d "$sdk/crt" ] || { echo "Microsoft's libraries are missing. Run: scripts/setup.sh windows" >&2; exit 1; }
triple=x86_64-pc-windows-msvc
export LIB="$sdk/crt/lib/x86_64;$sdk/sdk/lib/ucrt/x86_64;$sdk/sdk/lib/um/x86_64"
export CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER=lld-link
# With Microsoft's runtime inside, the exe needs nothing installed.
export RUSTFLAGS="-C target-feature=+crt-static $(short_paths)"

(cd core && blood pkg fetch)
cargo +1.99.1 rustc --locked --release --no-default-features --bin acomusic --target $triple --manifest-path app/Cargo.toml "$@"
name=dist/acomusic-$version-windows
cp "$CARGO_TARGET_DIR/$triple/release/acomusic.exe" "$name-portable.exe"
if command -v makensis > /dev/null; then
  makensis -V2 -DVERSION="$version" -DEXE="$PWD/$name-portable.exe" -DOUT="$PWD/$name-setup.exe" packaging/windows.nsi
else
  echo "no installer: makensis is missing" >&2
fi
wc -c "$name"-*.exe
