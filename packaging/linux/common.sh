# Shared by install.sh and the .deb's scripts: the system user, the owner
# screen's first password, the firewall. Needs: root, systemd.

ZC_USER=zrzur-cafe
ZC_DATA=/var/lib/zrzur-cafe
ZC_APP=/opt/zrzur-cafe-server
ZC_ETC=/etc/zrzur-cafe-server

zc_user() {
    if ! getent passwd "$ZC_USER" >/dev/null; then
        useradd --system --home-dir "$ZC_DATA" --no-create-home --shell /usr/sbin/nologin "$ZC_USER"
    fi
    install -d -o "$ZC_USER" -g "$ZC_USER" -m 0750 "$ZC_DATA"
}

# A server has no screen: the owner opens the panel from another device, with
# this password (shown once, kept for root only). Changed later in the panel
# or with: echo 'new password' | sudo -u zrzur-cafe /opt/zrzur-cafe-server/zrzur-cafe-box set-owner-password --data /var/lib/zrzur-cafe
zc_first_password() {
    install -d -m 0700 "$ZC_ETC"
    if [ -s "$ZC_ETC/owner-password" ]; then
        return 0
    fi
    # exactly 16 characters, easy to read (no 0/O, 1/l/I)
    pw=$(LC_ALL=C tr -dc 'A-HJ-NP-Za-km-z2-9' < /dev/urandom | head -c 16)
    printf '%s\n' "$pw" | runuser -u "$ZC_USER" -- "$ZC_APP/zrzur-cafe-box" set-owner-password --data "$ZC_DATA" >/dev/null
    umask 077
    printf '%s\n' "$pw" > "$ZC_ETC/owner-password"
}

# The café's network (private addresses) may reach the box; nothing else
zc_firewall() {
    if command -v ufw >/dev/null 2>&1 && ufw status 2>/dev/null | grep -q '^Status: active'; then
        for net in 10.0.0.0/8 172.16.0.0/12 192.168.0.0/16; do
            ufw allow proto udp from "$net" to any port 47800 comment 'Zrzur Cafe' >/dev/null
            ufw allow proto tcp from "$net" to any port 47801,47802,7880,7881 comment 'Zrzur Cafe' >/dev/null
            ufw allow proto udp from "$net" to any port 50000:50200 comment 'Zrzur Cafe voice' >/dev/null
        done
        echo "Firewall (ufw): the café's network may reach the server."
    elif command -v firewall-cmd >/dev/null 2>&1 && firewall-cmd --state >/dev/null 2>&1; then
        for p in 47800/udp 47801/tcp 47802/tcp 7880/tcp 7881/tcp 50000-50200/udp; do
            firewall-cmd --permanent --add-port="$p" >/dev/null
        done
        firewall-cmd --reload >/dev/null
        echo "Firewall (firewalld): ports opened in the default zone; keep that zone for the café's network only."
    fi
}

zc_firewall_off() {
    if command -v ufw >/dev/null 2>&1; then
        ufw status numbered 2>/dev/null | grep -q 'Zrzur Cafe' || return 0
        for net in 10.0.0.0/8 172.16.0.0/12 192.168.0.0/16; do
            ufw delete allow proto udp from "$net" to any port 47800 >/dev/null 2>&1
            ufw delete allow proto tcp from "$net" to any port 47801,47802,7880,7881 >/dev/null 2>&1
            ufw delete allow proto udp from "$net" to any port 50000:50200 >/dev/null 2>&1
        done
    fi
    if command -v firewall-cmd >/dev/null 2>&1 && firewall-cmd --state >/dev/null 2>&1; then
        for p in 47800/udp 47801/tcp 47802/tcp 7880/tcp 7881/tcp 50000-50200/udp; do
            firewall-cmd --permanent --remove-port="$p" >/dev/null 2>&1
        done
        firewall-cmd --reload >/dev/null 2>&1
    fi
}

zc_hello() {
    ips=$(hostname -I 2>/dev/null | tr ' ' '\n' | grep -E '^(10|172\.(1[6-9]|2[0-9]|3[01])|192\.168)\.' | head -n 3)
    echo
    echo "Zrzur Café server is running."
    echo "  Gaming PCs find it by themselves (or install the app with /BOX=<this server's address>)."
    for ip in $ips; do
        echo "  Owner panel: http://$ip:47802"
    done
    if [ -s "$ZC_ETC/owner-password" ]; then
        echo "  Panel password: $(cat "$ZC_ETC/owner-password")   (also in $ZC_ETC/owner-password, root only)"
    fi
    echo "  Logs: journalctl -u zrzur-cafe-server   Data: $ZC_DATA"
}
