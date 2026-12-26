#!/usr/bin/env bash
# Builds acomusic for Windows (64-bit Intel and AMD) on Linux, as dist/acomusic-windows-x86_64.zip.
#
#   SDK=~/windows-sdk scripts/build-windows.sh [more cargo flags]
#
# Needs clang, lld-link and llvm-rc, `rustup target add x86_64-pc-windows-msvc`, and Microsoft's libraries in SDK:
#   xwin --accept-license --arch x86_64 splat --output ~/windows-sdk     https://github.com/Jake-Shadle/xwin
set -euo pipefail
cd "$(dirname "$0")/.."
sdk=$(realpath "${SDK:-$HOME/windows-sdk}")
triple=x86_64-pc-windows-msvc
export LIB="$sdk/crt/lib/x86_64;$sdk/sdk/lib/ucrt/x86_64;$sdk/sdk/lib/um/x86_64"
export CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER=lld-link
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$PWD/app/target}
# Panic messages hold source paths. Cutting them short saves space and keeps the user name out.
export RUSTFLAGS="--remap-path-prefix=$PWD=."
for d in ~ ~/.cargo/registry/src/* ~/.cargo/git/checkouts/*/*/crates; do RUSTFLAGS+=" --remap-path-prefix=$d=."; done

(cd core && blood pkg fetch)
cargo +1.99.1 rustc --locked --release --no-default-features --bin acomusic --target $triple --manifest-path app/Cargo.toml "$@"
made=$CARGO_TARGET_DIR/$triple/release
app=dist/acomusic
rm -rf $app $app-windows-x86_64.zip; mkdir -p $app
cp "$made/acomusic.exe" "$(ls -t "$made"/build/acomusic-*/out/acomusic_core.dll | head -1)" $app/
(cd dist && zip -9qr acomusic-windows-x86_64.zip acomusic)
wc -c $app/* $app-windows-x86_64.zip
