#!/bin/sh
# Zrzur Café server for Linux (x86_64, systemd): sudo ./install.sh
# Updates keep the café's data. Remove with: sudo ./uninstall.sh [--purge]
set -eu
here=$(cd "$(dirname "$0")" && pwd)
[ "$(id -u)" -eq 0 ] || { echo "Run as root: sudo $0"; exit 1; }
command -v systemctl >/dev/null || { echo "This needs systemd."; exit 1; }
[ "$(uname -m)" = x86_64 ] || { echo "This build is for x86_64 (64-bit PC) servers."; exit 1; }
. "$here/common.sh"

systemctl stop zrzur-cafe-server 2>/dev/null || true
install -d -m 0755 "$ZC_APP"
for f in zrzur-cafe-box livekit-server; do install -m 0755 "$here/$f" "$ZC_APP/$f"; done
for f in LICENSE NOTICE LIVEKIT-LICENSE common.sh uninstall.sh; do install -m 0644 "$here/$f" "$ZC_APP/$f"; done
chmod 0755 "$ZC_APP/uninstall.sh"
install -m 0644 "$here/zrzur-cafe-server.service" /etc/systemd/system/zrzur-cafe-server.service
[ -e /etc/default/zrzur-cafe-server ] || install -m 0644 "$here/zrzur-cafe-server.default" /etc/default/zrzur-cafe-server

zc_user
zc_first_password
zc_firewall
systemctl daemon-reload
systemctl enable --now zrzur-cafe-server >/dev/null
sleep 2
systemctl is-active --quiet zrzur-cafe-server || { echo "The server did not start: journalctl -u zrzur-cafe-server"; exit 1; }
zc_hello
