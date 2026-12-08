#!/bin/sh
# Build the Linux server packages inside Ubuntu 22.04 (glibc 2.35: the
# result runs on Ubuntu 22.04+ and Debian 12+), from Windows or Linux:
#   docker run --rm -v <cafe repo>:/src:ro -v <cache folder>:/cache ubuntu:22.04 sh /src/packaging/linux/build.sh
# On Windows or macOS, keep the build folder on a Docker volume (a Linux
# filesystem): a shared folder is far too slow for libwebrtc's 60 000 files:
#   ... -v zrzur-cafe-linux-target:/cache/target ...
# Out: /cache/out/zrzur-cafe-server_<v>_amd64.deb and zrzur-cafe-server-<v>-linux-x86_64.tar.gz
set -eu
LIVEKIT=1.13.11
LIVEKIT_SHA=1e9ee90ca301e1842b2887fc77cb122759756a9c8aeb4334ee91de3325ec43fb
export CARGO_TARGET_DIR=/cache/target CARGO_HOME=/cache/cargo RUSTUP_HOME=/cache/rustup DEBIAN_FRONTEND=noninteractive
export PATH="$CARGO_HOME/bin:$PATH"
apt-get update -qq && apt-get install -y -qq --no-install-recommends ca-certificates curl gnupg build-essential cmake pkg-config \
    libglib2.0-dev libx11-dev libxext-dev libxfixes-dev libxdamage-dev libxrandr-dev libxcomposite-dev libdrm-dev libgbm-dev >/dev/null
# libwebrtc's own libc++ needs clang 21 or later; Ubuntu 22.04 has 14, so
# take it from LLVM's signed apt repository
CLANG=21
if ! command -v clang++-$CLANG >/dev/null; then
    curl -fsSL https://apt.llvm.org/llvm-snapshot.gpg.key | gpg --dearmor -o /usr/share/keyrings/llvm.gpg
    echo "deb [signed-by=/usr/share/keyrings/llvm.gpg] https://apt.llvm.org/jammy/ llvm-toolchain-jammy-$CLANG main" > /etc/apt/sources.list.d/llvm.list
    apt-get update -qq && apt-get install -y -qq --no-install-recommends clang-$CLANG lld-$CLANG >/dev/null
fi
export CC=clang-$CLANG CXX=clang++-$CLANG
command -v cargo >/dev/null || curl -fsSL https://sh.rustup.rs | sh -s -- -y -q --profile minimal --default-toolchain stable
cd /src
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
cargo build --release --locked -p zrzur-cafe-box -j "${JOBS:-2}"

# LiveKit's own server (Apache-2.0), the release this box was tested with
lk=/cache/livekit_${LIVEKIT}_linux_amd64.tar.gz
[ -s "$lk" ] || curl -fsSL -o "$lk" "https://github.com/livekit/livekit/releases/download/v${LIVEKIT}/livekit_${LIVEKIT}_linux_amd64.tar.gz"
echo "$LIVEKIT_SHA  $lk" | sha256sum -c -

stage=/cache/stage/zrzur-cafe-server-$version
rm -rf /cache/stage && mkdir -p "$stage" /cache/out
tar -xzf "$lk" -C "$stage" livekit-server
cp "$CARGO_TARGET_DIR/release/zrzur-cafe-box" "$stage/"
cp LICENSE NOTICE "$stage/"
cp packaging/linux/LIVEKIT-LICENSE "$stage/"
cp packaging/linux/common.sh packaging/linux/install.sh packaging/linux/uninstall.sh \
   packaging/linux/zrzur-cafe-server.service packaging/linux/zrzur-cafe-server.default "$stage/"
cp packaging/linux/README.txt "$stage/"
chmod 0755 "$stage/install.sh" "$stage/uninstall.sh" "$stage/zrzur-cafe-box" "$stage/livekit-server"
tar -C /cache/stage -czf "/cache/out/zrzur-cafe-server-$version-linux-x86_64.tar.gz" "zrzur-cafe-server-$version"

# the .deb (Debian 12+, Ubuntu 22.04+)
deb=/cache/stage/deb
mkdir -p "$deb/DEBIAN" "$deb/opt/zrzur-cafe-server" "$deb/lib/systemd/system" "$deb/etc/default" "$deb/usr/share/doc/zrzur-cafe-server"
for f in zrzur-cafe-box livekit-server; do install -m 0755 "$stage/$f" "$deb/opt/zrzur-cafe-server/$f"; done
for f in LICENSE NOTICE LIVEKIT-LICENSE common.sh; do install -m 0644 "$stage/$f" "$deb/opt/zrzur-cafe-server/$f"; done
install -m 0644 packaging/linux/zrzur-cafe-server.service "$deb/lib/systemd/system/zrzur-cafe-server.service"
install -m 0644 packaging/linux/zrzur-cafe-server.default "$deb/etc/default/zrzur-cafe-server"
install -m 0644 LICENSE "$deb/usr/share/doc/zrzur-cafe-server/copyright"
for f in postinst prerm postrm; do install -m 0755 "packaging/linux/deb/$f" "$deb/DEBIAN/$f"; done
echo /etc/default/zrzur-cafe-server > "$deb/DEBIAN/conffiles"
size=$(du -ks "$deb/opt" | cut -f1)
cat > "$deb/DEBIAN/control" <<CONTROL
Package: zrzur-cafe-server
Version: $version
Architecture: amd64
Maintainer: Zrzur <support@zrzur.com>
Installed-Size: $size
Depends: libc6 (>= 2.35), passwd, systemd
Section: net
Priority: optional
Homepage: https://zrzur.com
Description: Zrzur Café server: chat and voice for the PCs of one café
 Accounts, text and voice rooms for every gaming PC in the café, on the
 café's own network, with an owner panel in the browser. Runs as the
 systemd service zrzur-cafe-server; the café's data stays in
 /var/lib/zrzur-cafe.
CONTROL
dpkg-deb --root-owner-group --build "$deb" "/cache/out/zrzur-cafe-server_${version}_amd64.deb" >/dev/null
ls -l /cache/out
