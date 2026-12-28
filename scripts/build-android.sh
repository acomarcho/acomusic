#!/usr/bin/env bash
# Build the small, signed arm64 release APK and print the size of each part.
#   scripts/build-android.sh            build, as dist/acomusic-VERSION-android.apk
#   scripts/build-android.sh --install  build, then install and open it in the emulator
# For testing only:
#   ACOMUSIC_OPEN=1   the same code, but scripts/test_android.py can get into the app's data folder, and
#                     music without a network is paused after 45 s instead of 5 minutes
#   ACOMUSIC_QUICK=1  that, with incremental native builds and a cached Android host (a bigger APK)
# `scripts/setup.sh android` gets what it needs. An Android SDK somewhere else: ANDROID_HOME.
# Android only updates an app when the new one has the same key. ANDROID_KEYSTORE (the file, with one key)
# and ANDROID_KEYSTORE_PASSWORD are yours. Without them it makes a debug key once and keeps it in ACOMUSIC_WORK.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
app=$root/app
cd "$root"
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-${ACOMUSIC_WORK:-$HOME/.cache/acomusic-build}/android-target}
. scripts/common.sh
export ANDROID_HOME=${ANDROID_HOME:-$work/android-sdk}
export ANDROID_NDK_HOME=${ANDROID_NDK_HOME:-$(ls -d "$ANDROID_HOME"/ndk/* | sort -V | tail -1)}
export PATH=$PATH:$ANDROID_HOME/kotlinc/bin
out=$CARGO_TARGET_DIR/apk
log=$CARGO_TARGET_DIR/build.log
# The packaging step looks for the latest Blood output. Keep unoptimised
# libraries out of the search path of a later release from this checkout.
if [ -n "${ACOMUSIC_QUICK:-}" ]; then
  export CARGO_TARGET_DIR=$CARGO_TARGET_DIR/quick
fi
libs=$CARGO_TARGET_DIR/extra/lib/arm64-v8a
open=()
apk=$out/acomusic.apk
tools=$(ls -d "$ANDROID_HOME"/build-tools/* | sort -V | tail -1)
strip=$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin/llvm-strip
mkdir -p "$libs" "$out"

if [ -n "${ACOMUSIC_QUICK:-}" ]; then
  export CARGO_PROFILE_RELEASE_LTO=off CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 CARGO_PROFILE_RELEASE_OPT_LEVEL=1
  export CARGO_PROFILE_RELEASE_INCREMENTAL=true
  ACOMUSIC_OPEN=1
fi
if [ -n "${ACOMUSIC_OPEN:-}" ]; then
  apk=$out/acomusic-open.apk
  export ACOMUSIC_PATIENCE=${ACOMUSIC_PATIENCE:-6}
  sed 's/android:allowBackup=/android:debuggable="true" &/' "$app/android/AndroidManifest.xml" > "$CARGO_TARGET_DIR/open.xml"
  open=(--android-manifest "$CARGO_TARGET_DIR/open.xml")
fi

# Rune wants javac for the resource ids. The Java runtime has it built in, just without the command.
bin=$CARGO_TARGET_DIR/bin
mkdir -p "$bin"
command -v javac > /dev/null || {
  printf '#!/bin/sh\nexec java -m jdk.compiler/com.sun.tools.javac.Main "$@"\n' > "$bin/javac"
  chmod +x "$bin/javac"
}
export PATH=$PATH:$bin

# A crash ends the app, so the tables for unwinding the stack (3 MB) have no use.
export CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS="-C force-unwind-tables=no -C link-arg=-Wl,--gc-sections,--icf=all"

echo "== Blood, Rust, Kotlin and APK"
(cd core && blood pkg fetch)
# Quiets a JDK 25 warning from apksigner.
export JAVA_TOOL_OPTIONS=--enable-native-access=ALL-UNNAMED
# The library check only knows NDK libraries, so it would reject libacomusic_core.so.
args=(android build --manifest-path "$app/Cargo.toml" --release --strip symbols --skip-so-check "${open[@]}" -o "$out")
if [ -n "${ACOMUSIC_QUICK:-}" ]; then
  bash scripts/android-host.sh "$out" "$tools" "$strip" "${args[@]}" > "$log" 2>&1 || { tail -40 "$log" >&2; exit 1; }
else
  rune "${args[@]}" > "$log" 2>&1 || { tail -40 "$log" >&2; exit 1; }
fi

echo "== Add libacomusic_core.so and sign"
# rune can pack more libraries out of a folder, but this one only comes out of the build it runs itself.
# Other worktrees may build in the same folder. Each build's `output` names the sources it came from.
built=$(grep -lF "rerun-if-changed=$app/../core/" "$CARGO_TARGET_DIR"/aarch64-linux-android/release/build/acomusic-*/output | xargs ls -t | head -1) ||
  { echo "no Blood library built from $app/../core" >&2; exit 1; }
core=${built%/output}/out/libacomusic_core.so
"$strip" --strip-all "$core" -o "$libs/libacomusic_core.so"
if [ -n "${ACOMUSIC_QUICK:-}" ]; then
  "$strip" --strip-all "$CARGO_TARGET_DIR/aarch64-linux-android/release/libacomusic.so" -o "$libs/libacomusic.so"
  cp "$out/quick-host.apk" "$out/unaligned.apk"
  (cd "$CARGO_TARGET_DIR/extra" && zip -q0 "$out/unaligned.apk" lib/arm64-v8a/libacomusic{,_core}.so)
else
  cp "$out/acomusic-arm64-v8a.apk" "$out/unaligned.apk"
  (cd "$CARGO_TARGET_DIR/extra" && zip -q -9 "$out/unaligned.apk" lib/arm64-v8a/libacomusic_core.so)
fi
"$tools/zipalign" -f -P 16 4 "$out/unaligned.apk" "$apk"
if [ -n "${ANDROID_KEYSTORE:-}" ]; then
  "$tools/apksigner" sign --ks "$ANDROID_KEYSTORE" --ks-pass env:ANDROID_KEYSTORE_PASSWORD "$apk"
else
  key=$work/android-debug.keystore
  [ -f "$key" ] || keytool -genkeypair -keystore "$key" -storepass android -alias androiddebugkey \
    -dname "CN=Android Debug" -keyalg RSA -keysize 2048 -validity 10000 2>/dev/null
  "$tools/apksigner" sign --ks "$key" --ks-pass pass:android "$apk"
fi
"$tools/apksigner" verify "$apk" 2>/dev/null
rm -f "$out/unaligned.apk" "$apk.idsig"

echo "== Sizes"
unzip -lv "$apk" | awk '/\.so$|\.dex$|\.arsc$|AndroidManifest|META-INF/ { printf "%-34s %9d bytes, %9d in the APK\n", $8, $1, $3 }'
printf '%-34s %9d bytes\n' "total APK" "$(stat -c %s "$apk")"
if [ -z "${ACOMUSIC_OPEN:-}" ]; then
  cp "$apk" "$root/dist/acomusic-$version-android.apk"
  apk=$root/dist/acomusic-$version-android.apk
fi
echo "$apk"

if [ "${1:-}" = --install ]; then
  "$root/scripts/android-install.sh" "$apk" dev.acomusic.app/.Screen
fi
