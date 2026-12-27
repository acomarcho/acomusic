#!/usr/bin/env bash
# Kotlin, resources and the manifest don't depend on native code. Cache only
# those parts, without Rune's signature or either native library.
set -euo pipefail
out=$1 tools=$2 strip=$3
shift 3
app=$PWD/app
cache=$out/quick-host.apk
plan=$(rune "$@" --dry-run)
host=$(awk -F 'rune_kotlin: +' '/rune_kotlin:/ {print $2}' <<< "$plan")
api=$(awk '/min_sdk:/ {print $2}' <<< "$plan")
[[ $host = */src/main/java/dev/rune && $api =~ ^[0-9]+$ ]] || { echo "unexpected Rune build plan: $plan"; exit 1; }
key=$({
  printf '%s\n' "$plan" &&
  sha256sum "$(command -v rune)" app/{Cargo.toml,Cargo.lock,rune.toml} "$CARGO_TARGET_DIR/open.xml" scripts/{build-android,android-host}.sh &&
  find -L app/android "${host%/src/main/java/dev/rune}" -type f -print0 | sort -z | xargs -0 sha256sum &&
  stat -Lc '%n %s %y' "$(command -v kotlinc)" "$(command -v java)" "$tools"/aapt2 "$tools"/lib/d8.jar "$ANDROID_HOME"/platforms/*/android.jar
} | sha256sum)
if [[ ! -f $cache || $(cat "$cache.key" 2>/dev/null) != "$key" ]]; then
  rune "$@"
  cp "$out/acomusic-arm64-v8a.apk" "$cache.new"
  zip -qd "$cache.new" 'lib/*' 'META-INF/*'
  rm -f "$cache.key"
  mv "$cache.new" "$cache"
  echo "$key" > "$cache.key"
else
  # Same native build as Rune's build_cargo_command_spec.
  ndk=${strip%/*}
  CC_aarch64_linux_android=$ndk/aarch64-linux-android$api-clang AR_aarch64_linux_android=$ndk/llvm-ar \
    CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER=$ndk/aarch64-linux-android$api-clang \
    cargo build --manifest-path "$app/Cargo.toml" --target aarch64-linux-android -p acomusic --release --no-default-features
fi
