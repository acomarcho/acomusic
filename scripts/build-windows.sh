#!/usr/bin/env bash
# Builds acomusic for Windows (64-bit Intel and AMD) on Linux, as one file, dist/acomusic.exe.
#
#   SDK=~/windows-sdk scripts/build-windows.sh [more cargo flags]
#
# Needs clang, lld-link, llvm-lib and llvm-rc, `rustup target add x86_64-pc-windows-msvc`, and Microsoft's libraries in SDK:
#   xwin --accept-license --arch x86_64 splat --output ~/windows-sdk     https://github.com/Jake-Shadle/xwin
set -euo pipefail
cd "$(dirname "$0")/.."
sdk=$(realpath "${SDK:-$HOME/windows-sdk}")
triple=x86_64-pc-windows-msvc
export LIB="$sdk/crt/lib/x86_64;$sdk/sdk/lib/ucrt/x86_64;$sdk/sdk/lib/um/x86_64"
export CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER=lld-link
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$PWD/app/target}
# Panic messages hold source paths. Cutting them short saves space and keeps the user name out.
# With Microsoft's runtime inside, the exe needs nothing installed.
export RUSTFLAGS="-C target-feature=+crt-static --remap-path-prefix=$PWD=."
for d in ~ ~/.cargo/registry/src/* ~/.cargo/git/checkouts/*/*/crates; do RUSTFLAGS+=" --remap-path-prefix=$d=."; done

(cd core && blood pkg fetch)
cargo +1.99.1 rustc --locked --release --no-default-features --bin acomusic --target $triple --manifest-path app/Cargo.toml "$@"
mkdir -p dist
cp "$CARGO_TARGET_DIR/$triple/release/acomusic.exe" dist/
wc -c dist/acomusic.exe
