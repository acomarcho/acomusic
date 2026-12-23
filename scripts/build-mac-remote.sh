# Runs on the Mac, under zsh. Called by build-mac.sh.
set -eu
app_dir=$1 core_dir=$2 core_pkg=$3 version=$4; shift 4
export PATH=$HOME/.blood/bin:$HOME/.cargo/bin:$PATH
export MACOSX_DEPLOYMENT_TARGET=15.0
root=~/pulse-build out=~/pulse-build/out triple=aarch64-apple-darwin
mkdir -p $out/core

cd $root/src/$core_dir
blood pkg fetch
nice blood build $core_pkg --opt ${CORE_OPT:-z} --emit staticlib --emit-header $out/core/pulse.h -o $out/core/libpulse.a

# Size flags from Rune's scripts/build-release-lean.sh. `--target` keeps them off build scripts.
cd $root/src/$app_dir
export PULSE_CORE_DIR=$out/core CARGO_TARGET_DIR=$root/target
export RUSTFLAGS="-C force-unwind-tables=no -C link-arg=-Wl,-dead_strip -C link-arg=-Wl,-no_exported_symbols -C link-arg=-Wl,-x"
nice cargo +1.99.1 build --locked --release --target $triple "$@"

app=$out/Pulse.app
rm -rf $app $out/Pulse.app.zip
mkdir -p $app/Contents/MacOS
cp $CARGO_TARGET_DIR/$triple/release/pulse $app/Contents/MacOS/Pulse
cat > $app/Contents/Info.plist <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleName</key><string>Pulse</string>
  <key>CFBundleIdentifier</key><string>dev.pulse.app</string>
  <key>CFBundleExecutable</key><string>Pulse</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>LSMinimumSystemVersion</key><string>$MACOSX_DEPLOYMENT_TARGET</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.music</string>
  <key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
codesign --force --sign - $app
codesign --verify --strict $app
ditto -c -k --keepParent $app $out/Pulse.app.zip
echo "core archive  $(stat -f %z $out/core/libpulse.a)"
echo "binary        $(stat -f %z $app/Contents/MacOS/Pulse)"
echo "Pulse.app     $(find $app -type f -exec stat -f %z {} + | awk '{s+=$1} END {print s}')"
echo "Pulse.app.zip $(stat -f %z $out/Pulse.app.zip)"
