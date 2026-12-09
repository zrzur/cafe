#!/bin/sh
# Build the macOS player app (.dmg) on a Mac:
#   sh packaging/macos/build.sh <aarch64-apple-darwin | x86_64-apple-darwin>
# Needs: Rust with that target, Xcode's command line tools.
# Out: target/macos/Zrzur-Cafe-<v>-mac-<arch>.dmg
# The café's server runs on Windows or Linux; macOS gets the player only.
set -eu
target=${1:-aarch64-apple-darwin}
case $target in
    aarch64-apple-darwin) arch=apple-silicon ;;
    x86_64-apple-darwin) arch=intel ;;
    *) echo "unknown target $target"; exit 1 ;;
esac
cd "$(dirname "$0")/../.."
repo=$(pwd)
tdir=${CARGO_TARGET_DIR:-$repo/target}
out=$tdir/macos
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
mkdir -p "$out"

cargo build --release --locked --target "$target" -p zrzur-cafe-player
bin=$tdir/$target/release

# --- the player: Zrzur Café.app in a disk image ---
stage=$(mktemp -d)
app="$stage/Zrzur Café.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$bin/zrzur-cafe" "$app/Contents/MacOS/zrzur-cafe"
# the icon, from the 512 px picture
icons=$(mktemp -d)/icon.iconset
mkdir -p "$icons"
for s in 16 32 128 256; do
    sips -z $s $s player/assets/icon.png --out "$icons/icon_${s}x${s}.png" >/dev/null
    d=$((s * 2))
    sips -z $d $d player/assets/icon.png --out "$icons/icon_${s}x${s}@2x.png" >/dev/null
done
cp player/assets/icon.png "$icons/icon_512x512.png"
iconutil -c icns "$icons" -o "$app/Contents/Resources/icon.icns"
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleName</key><string>Zrzur Café</string>
  <key>CFBundleDisplayName</key><string>Zrzur Café</string>
  <key>CFBundleIdentifier</key><string>com.zrzur.cafe</string>
  <key>CFBundleExecutable</key><string>zrzur-cafe</string>
  <key>CFBundleIconFile</key><string>icon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSMicrophoneUsageDescription</key><string>Zrzur Café uses the microphone so the players in your room can hear you.</string>
  <key>NSLocalNetworkUsageDescription</key><string>Zrzur Café finds the café's server on the local network and talks with the players there.</string>
</dict></plist>
PLIST
# The linker signs the program only; sign the whole app (ad hoc: there is no
# Developer ID yet), or a downloaded copy is called "damaged"
codesign --force --deep --sign - "$app"
codesign --verify --deep --strict "$app"
ln -s /Applications "$stage/Applications"
dmg="$out/Zrzur-Cafe-$version-mac-$arch.dmg"
hdiutil create -volname "Zrzur Café" -srcfolder "$stage" -fs HFS+ -format UDZO -ov "$dmg" >/dev/null

ls -l "$out"
