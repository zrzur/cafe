# Shared by install.sh and uninstall.sh: where things go, the service's own
# user, the owner screen's first password, the firewall. Needs: root, macOS.

ZC_USER=_zrzurcafe
ZC_LABEL=com.zrzur.cafe-server
ZC_APP=/usr/local/zrzur-cafe-server
ZC_ETC=/usr/local/etc/zrzur-cafe-server
ZC_DATA="/Library/Application Support/ZrzurCafe"
ZC_LOGS=/Library/Logs/ZrzurCafe
ZC_PLIST=/Library/LaunchDaemons/$ZC_LABEL.plist

# A hidden system user (like _www): the server never runs as root
zc_user() {
    if ! dscl . -read "/Users/$ZC_USER" >/dev/null 2>&1; then
        # a free id below 500 (system accounts), the same for user and group
        id=300
        while dscl . -list /Users UniqueID | awk '{print $2}' | grep -qx "$id" \
            || dscl . -list /Groups PrimaryGroupID | awk '{print $2}' | grep -qx "$id"; do
            id=$((id + 1))
        done
        dscl . -create "/Groups/$ZC_USER"
        dscl . -create "/Groups/$ZC_USER" PrimaryGroupID "$id"
        dscl . -create "/Groups/$ZC_USER" RealName "Zrzur Café server"
        dscl . -create "/Users/$ZC_USER"
        dscl . -create "/Users/$ZC_USER" UniqueID "$id"
        dscl . -create "/Users/$ZC_USER" PrimaryGroupID "$id"
        dscl . -create "/Users/$ZC_USER" UserShell /usr/bin/false
        dscl . -create "/Users/$ZC_USER" NFSHomeDirectory /var/empty
        dscl . -create "/Users/$ZC_USER" RealName "Zrzur Café server"
        dscl . -create "/Users/$ZC_USER" IsHidden 1
        dscl . -create "/Users/$ZC_USER" Password '*'
    fi
    install -d -o "$ZC_USER" -g "$ZC_USER" -m 0750 "$ZC_DATA"
    install -d -o "$ZC_USER" -g "$ZC_USER" -m 0750 "$ZC_LOGS"
}

# The owner opens the panel from another device with this password (shown
# once, kept for root only). Changed later in the panel, or with:
#   echo 'new password' | sudo -u _zrzurcafe /usr/local/zrzur-cafe-server/zrzur-cafe-box set-owner-password --data "/Library/Application Support/ZrzurCafe"
zc_first_password() {
    # the folder is readable (the service reads its options there); the
    # password file in it is for root only
    install -d -m 0755 "$ZC_ETC"
    if [ -s "$ZC_ETC/owner-password" ]; then
        return 0
    fi
    # exactly 16 characters, easy to read (no 0/O, 1/l/I)
    pw=$(LC_ALL=C tr -dc 'A-HJ-NP-Za-km-z2-9' < /dev/urandom | head -c 16)
    printf '%s\n' "$pw" | sudo -u "$ZC_USER" "$ZC_APP/zrzur-cafe-box" set-owner-password --data "$ZC_DATA" >/dev/null
    (umask 077 && printf '%s\n' "$pw" > "$ZC_ETC/owner-password")
}

# macOS's firewall works per program: when it is on, let the box and its
# voice server take connections (the café's network reaches them; the
# router keeps the internet out)
zc_firewall() {
    fw=/usr/libexec/ApplicationFirewall/socketfilterfw
    [ -x "$fw" ] || return 0
    if "$fw" --getglobalstate 2>/dev/null | grep -qi 'enabled'; then
        for p in zrzur-cafe-box livekit-server; do
            "$fw" --add "$ZC_APP/$p" >/dev/null 2>&1 || true
            "$fw" --unblockapp "$ZC_APP/$p" >/dev/null 2>&1 || true
        done
        echo "Firewall: the server may take connections from the café's network."
    fi
}

zc_firewall_off() {
    fw=/usr/libexec/ApplicationFirewall/socketfilterfw
    [ -x "$fw" ] || return 0
    for p in zrzur-cafe-box livekit-server; do
        "$fw" --remove "$ZC_APP/$p" >/dev/null 2>&1 || true
    done
}

zc_hello() {
    ips=$(ifconfig 2>/dev/null | awk '/inet /{print $2}' | grep -E '^(10|172\.(1[6-9]|2[0-9]|3[01])|192\.168)\.' | head -n 3)
    echo
    echo "Zrzur Café server is running."
    echo "  Gaming PCs find it by themselves (or install the app with /BOX=<this Mac's address>)."
    echo "  Owner panel on this Mac: http://127.0.0.1:47802"
    for ip in $ips; do
        echo "  Owner panel from other devices: http://$ip:47802"
    done
    if [ -s "$ZC_ETC/owner-password" ]; then
        echo "  Panel password: $(cat "$ZC_ETC/owner-password")   (also in $ZC_ETC/owner-password, root only)"
    fi
    echo "  Log: $ZC_LOGS/box.log   Data: $ZC_DATA"
}
