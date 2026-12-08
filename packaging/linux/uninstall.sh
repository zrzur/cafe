#!/bin/sh
# Remove the Zrzur Café server. The café's data stays unless --purge is given.
set -eu
[ "$(id -u)" -eq 0 ] || { echo "Run as root: sudo $0"; exit 1; }
here=$(cd "$(dirname "$0")" && pwd)
. "$here/common.sh"
systemctl disable --now zrzur-cafe-server 2>/dev/null || true
rm -f /etc/systemd/system/zrzur-cafe-server.service
systemctl daemon-reload
zc_firewall_off
if [ "${1:-}" = "--purge" ]; then
    rm -rf "$ZC_DATA" "$ZC_ETC" /etc/default/zrzur-cafe-server
    userdel "$ZC_USER" 2>/dev/null || true
    echo "Removed, with the café's data."
else
    echo "Removed. The café's data stays in $ZC_DATA (sudo $0 --purge removes it)."
fi
rm -rf "$ZC_APP"
