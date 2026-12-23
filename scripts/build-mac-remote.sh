# Runs on the Mac, under zsh. Called by build-mac.sh.
set -eu
out=~/pulse-build/$1; shift
export PATH=$HOME/.blood/bin:$HOME/.cargo/bin:$PATH MACOSX_DEPLOYMENT_TARGET=15.0
triple=aarch64-apple-darwin

cd $out/src/core && blood pkg fetch
cd ../app
# The dylib is for Android and doubles the slow last step. This is only the Mac's copy of the file.
sed -i '' 's/, "cdylib"//' Cargo.toml
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
export CARGO_TARGET_DIR=$out/target
# Size flags from Rune's scripts/build-release-lean.sh.
export RUSTFLAGS="-C force-unwind-tables=no"
# Panic messages hold source paths. Cutting them short saves space and keeps the user name out.
for d in $HOME $HOME/.cargo/registry/src/*(N) $HOME/.cargo/git/checkouts/*/*/crates(N) $out/src; do
  RUSTFLAGS+=" --remap-path-prefix=$d=."
done
link=(-C link-arg=-Wl,-dead_strip -C link-arg=-Wl,-no_exported_symbols -C link-arg=-Wl,-x -C link-arg=-Wl,-map,$out/link.map)
nice cargo +1.99.1 rustc --locked --release --no-default-features --bin pulse --target $triple "$@" -- $link 2>&1 | grep -v Compiling
[[ $pipestatus[1] == 0 ]]

app=$out/Pulse.app
rm -rf $app $app.zip
mkdir -p $app/Contents/{MacOS,Resources}
cp $CARGO_TARGET_DIR/$triple/release/pulse $app/Contents/MacOS/Pulse
set=$out/icon.iconset; mkdir -p $set
for px in 32 128 256 512; do
  sips -z $px $px icon.png --out $set/icon_${px}x$px.png >/dev/null
done
sips -z 64 64 icon.png --out $set/icon_32x32@2x.png >/dev/null
iconutil -c icns $set -o $app/Contents/Resources/icon.icns
cat > $app/Contents/Info.plist <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleName</key><string>Pulse</string>
  <key>CFBundleIdentifier</key><string>dev.pulse.app</string>
  <key>CFBundleExecutable</key><string>Pulse</string>
  <key>CFBundleIconFile</key><string>icon</string>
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
ditto -c -k --keepParent $app $app.zip
echo "binary        $(stat -f %z $app/Contents/MacOS/Pulse)"
echo "Pulse.app     $(find $app -type f -exec stat -f %z {} + | awk '{s+=$1} END {print s}')"
echo "Pulse.app.zip $(stat -f %z $app.zip)"
