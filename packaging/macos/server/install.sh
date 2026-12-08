#!/bin/sh
# Zrzur Café server for macOS (11 or later): sudo ./install.sh
# Updates keep the café's data. Remove with: sudo ./uninstall.sh [--purge]
set -eu
here=$(cd "$(dirname "$0")" && pwd)
[ "$(id -u)" -eq 0 ] || { echo "Run as root: sudo $0"; exit 1; }
[ "$(uname -s)" = Darwin ] || { echo "This is the macOS server; for Linux, take the Linux package."; exit 1; }
want=$(cat "$here/ARCH" 2>/dev/null || echo "")
have=$(uname -m)
[ -z "$want" ] || [ "$want" = "$have" ] || { echo "This build is for $want Macs; this Mac is $have. Take the other macOS server package."; exit 1; }
. "$here/common.sh"

launchctl bootout "system/$ZC_LABEL" 2>/dev/null || true
install -d -m 0755 "$ZC_APP"
for f in zrzur-cafe-box livekit-server run.sh uninstall.sh; do install -m 0755 "$here/$f" "$ZC_APP/$f"; done
for f in LICENSE NOTICE LIVEKIT-LICENSE common.sh; do install -m 0644 "$here/$f" "$ZC_APP/$f"; done
# a download is marked as "from the internet"; these are the programs the
# owner chose to install, so clear the mark on the installed copies (they
# are signed for this Mac only: there is no Developer ID yet)
xattr -dr com.apple.quarantine "$ZC_APP" 2>/dev/null || true

zc_user
zc_first_password
[ -e "$ZC_ETC/options" ] || install -m 0644 "$here/options" "$ZC_ETC/options"
install -m 0644 "$here/$ZC_LABEL.plist" "$ZC_PLIST"
zc_firewall
launchctl bootstrap system "$ZC_PLIST"
launchctl enable "system/$ZC_LABEL"
ok=0
for _ in 1 2 3 4 5 6 7 8 9 10; do
    if nc -z 127.0.0.1 47801 2>/dev/null; then ok=1; break; fi
    sleep 1
done
[ "$ok" = 1 ] || { echo "The server did not start: see $ZC_LOGS/box.log and $ZC_LOGS/launchd.log"; exit 1; }
zc_hello
