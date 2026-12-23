#!/usr/bin/env bash
# Build the small, signed arm64 release APK and print the size of each part.
#   scripts/build-android.sh            build
#   scripts/build-android.sh --install  build, then install and open it in the emulator
# Without RUNE_ANDROID_KEYSTORE and RUNE_ANDROID_STORE_PASS it signs with a debug key.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
app=$root/spike/android
work=${PULSE_WORK:-$HOME/bloodtube-work}
export ANDROID_HOME=${ANDROID_HOME:-$work/android-sdk}
export ANDROID_NDK_HOME=${ANDROID_NDK_HOME:-$(ls -d "$ANDROID_HOME"/ndk/* | sort -V | tail -1)}
export PATH=$HOME/.blood/bin:$HOME/.cargo/bin:$work/rune-cli/bin:$ANDROID_HOME/kotlinc/bin:$PATH
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$work/android-target}
out=$CARGO_TARGET_DIR/apk
libs=$CARGO_TARGET_DIR/blood/lib/arm64-v8a
tools=$(ls -d "$ANDROID_HOME"/build-tools/* | sort -V | tail -1)
strip=$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin/llvm-strip
mkdir -p "$libs" "$out"

echo "== Blood"
(cd "$app/blood" && blood build spike --emit cdylib --target android-arm64 -o "$libs/libspike.so")
"$strip" --strip-all "$libs/libspike.so"

echo "== Rust, Kotlin and APK"
# Quiets a JDK 25 warning from apksigner.
export JAVA_TOOL_OPTIONS=--enable-native-access=ALL-UNNAMED
export PULSE_BLOOD_LIB_DIR=$libs
# The library check only knows NDK libraries, so it would reject libspike.so.
log=$CARGO_TARGET_DIR/build.log
rune android build --manifest-path "$app/Cargo.toml" --release --compact --strip symbols \
  --abi arm64-v8a --skip-so-check -o "$out" > "$log" 2>&1 || { tail -40 "$log" >&2; exit 1; }

echo "== Add libspike.so and sign"
# rune packs one library per ABI, so the Blood library goes in afterwards.
apk=$out/pulse-spike.apk
cp "$out/pulse_spike-arm64-v8a.apk" "$out/unaligned.apk"
(cd "$CARGO_TARGET_DIR/blood" && zip -q -9 "$out/unaligned.apk" lib/arm64-v8a/libspike.so)
"$tools/zipalign" -f -P 16 4 "$out/unaligned.apk" "$apk"
if [ -n "${RUNE_ANDROID_KEYSTORE:-}" ]; then
  "$tools/apksigner" sign --ks "$RUNE_ANDROID_KEYSTORE" --ks-pass env:RUNE_ANDROID_STORE_PASS \
    ${RUNE_ANDROID_KEY_ALIAS:+--ks-key-alias "$RUNE_ANDROID_KEY_ALIAS"} "$apk"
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
echo "$apk"

if [ "${1:-}" = --install ]; then
  "$root/scripts/android-install.sh" "$apk" dev.pulse.spike/dev.rune.RuneActivity
fi
