#!/bin/sh
# Build the macOS player app (.dmg) and server package (.tar.gz) on a Mac:
#   sh packaging/macos/build.sh <aarch64-apple-darwin | x86_64-apple-darwin>
# Needs: Rust with that target, Go (for LiveKit's server, built from its
# source at the tag below), Xcode's command line tools.
# Out: target/macos/Zrzur-Cafe-<v>-mac-<arch>.dmg and
#      target/macos/zrzur-cafe-server-<v>-macos-<arch>.tar.gz
set -eu
target=${1:-aarch64-apple-darwin}
case $target in
    aarch64-apple-darwin) arch=apple-silicon goarch=arm64 machine=arm64 ;;
    x86_64-apple-darwin) arch=intel goarch=amd64 machine=x86_64 ;;
    *) echo "unknown target $target"; exit 1 ;;
esac
LIVEKIT=1.13.11
cd "$(dirname "$0")/../.."
repo=$(pwd)
tdir=${CARGO_TARGET_DIR:-$repo/target}
out=$tdir/macos
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
mkdir -p "$out"

cargo build --release --locked --target "$target" -p zrzur-cafe-box -p zrzur-cafe-player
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

# --- LiveKit's server, from its source at the tested release ---
lk=$(mktemp -d)
git clone -q --depth 1 --branch "v$LIVEKIT" https://github.com/livekit/livekit "$lk/src"
(cd "$lk/src" && CGO_ENABLED=0 GOOS=darwin GOARCH=$goarch go build -trimpath -ldflags "-s -w" -o "$lk/livekit-server" ./cmd/server)
codesign --force --sign - "$lk/livekit-server"

# --- the server: a folder with install.sh, packed ---
name=zrzur-cafe-server-$version-macos-$arch
srv=$(mktemp -d)/$name
mkdir -p "$srv"
cp "$bin/zrzur-cafe-box" "$lk/livekit-server" "$srv/"
codesign --force --sign - "$srv/zrzur-cafe-box"
cp LICENSE NOTICE "$srv/"
cp "$lk/src/LICENSE" "$srv/LIVEKIT-LICENSE"
cp packaging/macos/server/common.sh packaging/macos/server/install.sh packaging/macos/server/uninstall.sh \
   packaging/macos/server/run.sh packaging/macos/server/options packaging/macos/server/README.txt \
   packaging/macos/server/com.zrzur.cafe-server.plist "$srv/"
echo "$machine" > "$srv/ARCH"
chmod 0755 "$srv/install.sh" "$srv/uninstall.sh" "$srv/run.sh" "$srv/zrzur-cafe-box" "$srv/livekit-server"
tar -C "$(dirname "$srv")" -czf "$out/$name.tar.gz" "$name"
ls -l "$out"
