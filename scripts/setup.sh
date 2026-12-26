#!/usr/bin/env bash
# Gets what a build needs, on any computer. Run it again whenever something is missing; what is there stays.
#
#   scripts/setup.sh linux|windows|android|mac ...
#
# Everything lands in your own folders: ~/.blood, ~/.cargo, and ACOMUSIC_WORK (~/.cache/acomusic-build). Programs that
# come with the system are only looked for, and it says which ones to install.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
work=${ACOMUSIC_WORK:-$HOME/.cache/acomusic-build}
export PATH=$HOME/.blood/bin:$HOME/.cargo/bin:$work/bin:$PATH
[ $# -gt 0 ] || { sed -n '2,7p' "$0"; exit 1; }
mkdir -p "$work/bin"
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT

need() { # COMMAND WHERE_TO_GET_IT
  command -v "$1" > /dev/null || { echo "missing: $1 ($2)" >&2; missing=1; }
}
missing=0
need curl "your package manager"
need cargo "https://rustup.rs"
for t; do
  case $t in
    linux) need clang "clang, 16 or newer"; need ld.lld "lld" ;;
    windows) need clang "clang, 16 or newer"; need lld-link "lld"; need llvm-lib "llvm"; need llvm-rc "llvm"; need makensis "nsis, for the installer" ;;
    android) need java "a JDK, 21 or newer"; need zip "zip"; need unzip "unzip" ;;
    mac) need codesign "a Mac with Xcode's command line tools: xcode-select --install" ;;
    *) echo "unknown: $t" >&2; exit 1 ;;
  esac
done
[ $missing = 0 ] || exit 1

rust=1.99.1 blood=0.0.21
rune=$(sed -n 's/^rune-json = .*rev = "\(.*\)".*/\1/p' "$root/app/Cargo.toml")
rustup toolchain list | grep -q "^$rust" || rustup toolchain install $rust --profile minimal
[ -x ~/.blood/toolchains/v$blood/blood ] || {
  curl -fsSL "https://github.com/anomalyco/blood/raw/v$blood/tools/install/install.sh" -o "$tmp/blood.sh"
  sh "$tmp/blood.sh" --version $blood
}

windows() {
  rustup target add --toolchain $rust x86_64-pc-windows-msvc
  sdk=${SDK:-$work/windows-sdk}
  [ -d "$sdk/crt" ] && return
  # Microsoft's own libraries, downloaded from Microsoft. This accepts the license of their build tools.
  xwin=0.10.0
  command -v xwin > /dev/null || cargo +$rust install xwin --version $xwin --locked --root "$work"
  xwin --accept-license --arch x86_64 --cache-dir "$tmp/xwin" splat --output "$sdk"
}

android() {
  rustup target add --toolchain $rust aarch64-linux-android
  # The `rune` command has to be the same version as the library.
  [ "$(cat "$work/rune-cli.rev" 2>/dev/null)" = "$rune" ] || {
    cargo +$rust install --git https://github.com/anomalyco/rune --rev "$rune" rune-cli --locked --root "$work" --force
    echo "$rune" > "$work/rune-cli.rev"
  }
  sdk=${ANDROID_HOME:-$work/android-sdk}
  manager=$(ls "$sdk"/cmdline-tools/*/bin/sdkmanager 2>/dev/null | tail -1) || true
  [ -n "$manager" ] || {
    case $(uname) in Darwin) os=mac ;; *) os=linux ;; esac
    curl -fsSL "https://dl.google.com/android/repository/commandlinetools-$os-13114758_latest.zip" -o "$tmp/tools.zip"
    mkdir -p "$sdk/cmdline-tools"; unzip -q "$tmp/tools.zip" -d "$tmp"; mv "$tmp/cmdline-tools" "$sdk/cmdline-tools/latest"
    manager=$sdk/cmdline-tools/latest/bin/sdkmanager
  }
  # It asks about licenses. `yes` ends with an error when nobody listens any more, so it is no part of a pipe here.
  "$manager" --sdk_root="$sdk" "platforms;android-36" "build-tools;36.1.0" "ndk;29.0.14206865" < <(yes 2>/dev/null) > "$tmp/sdk.log" 2>&1 || { tail "$tmp/sdk.log" >&2; exit 1; }
  command -v kotlinc > /dev/null || [ -x "$sdk/kotlinc/bin/kotlinc" ] || {
    curl -fsSL https://github.com/JetBrains/kotlin/releases/download/v2.4.21/kotlin-compiler-2.4.21.zip -o "$tmp/kotlin.zip"
    unzip -q "$tmp/kotlin.zip" -d "$sdk"
  }
}

for t; do
  case $t in windows | android) $t ;; esac
  echo "ready to build for $t"
done
