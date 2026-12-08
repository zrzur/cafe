#!/bin/bash
# Run inside the test container (as root): checks a running install.
# check.sh <phase>; prints PASS/FAIL lines
phase=${1:-installed}
fails=0
ok() { if eval "$2" >/dev/null 2>&1; then echo "PASS  $1"; else echo "FAIL  $1"; fails=$((fails+1)); fi; }
wait_for() { for _ in $(seq 1 "$2"); do eval "$1" >/dev/null 2>&1 && return 0; sleep 1; done; return 1; }
listening() { ss -ltnH "sport = :$1" | grep -q .; }
key() { curl -s http://127.0.0.1:47802/ | sed -n 's/.*const KEY = "\([^"]*\)".*/\1/p'; }
ip=$(hostname -I | awk '{print $1}')

case $phase in
installed)
    ok "service is active" "wait_for 'systemctl is-active --quiet zrzur-cafe-server' 20"
    ok "service starts with the server" "systemctl is-enabled --quiet zrzur-cafe-server"
    ok "runs as the zrzur-cafe user, not root" "ps -o user:20= -C zrzur-cafe-box | grep -qx zrzur-cafe"
    ok "LiveKit runs as zrzur-cafe too" "wait_for 'ps -o user:20= -C livekit-server | grep -qx zrzur-cafe' 20"
    ok "players' port 47801 listens" "wait_for 'listening 47801' 20"
    ok "voice port 7880 listens" "wait_for 'listening 7880' 20"
    ok "owner screen listens on the network (a password is set)" "ss -ltnH 'sport = :47802' | grep -q '0.0.0.0'"
    ok "data in /var/lib/zrzur-cafe, owned by the service" "[ \"\$(stat -c %U /var/lib/zrzur-cafe/cafe.db)\" = zrzur-cafe ]"
    ok "data folder closed to others" "[ \"\$(stat -c %a /var/lib/zrzur-cafe)\" = 750 ]"
    ok "first password kept for root only" "[ \"\$(stat -c %a /etc/zrzur-cafe-server/owner-password)\" = 600 ] && [ \$(wc -c < /etc/zrzur-cafe-server/owner-password) -ge 17 ]"
    ok "log in the journal" "journalctl -u zrzur-cafe-server --no-pager | grep -q 'players connect on port 47801'"
    ok "the box answers players looking for it (UDP 47800)" "python3 -c \"import socket;s=socket.socket(socket.AF_INET,socket.SOCK_DGRAM);s.settimeout(3);s.sendto(b'ZRZUR-CAFE?1',('127.0.0.1',47800));d=s.recv(512);assert b'cafe' in d\""
    k=$(key)
    ok "owner screen opens on the server itself" "[ \${#k} -gt 10 ]"
    ok "owner state answers, voice up" "curl -sf -H 'x-owner: $k' http://127.0.0.1:47802/api/state | python3 -c 'import json,sys;assert json.load(sys.stdin)[\"voice_up\"]'"
    ok "another device sees only the sign-in page" "curl -s http://$ip:47802/ | grep -q /login && ! curl -s http://$ip:47802/ | grep -q '$k'"
    pw=$(cat /etc/zrzur-cafe-server/owner-password)
    ok "wrong password refused" "[ \$(curl -s -o /dev/null -w '%{http_code}' -H 'content-type: application/json' -d '{\"password\":\"wrong-pass\"}' http://$ip:47802/login) = 401 ]"
    ok "the printed password signs in" "curl -s -c /tmp/j -o /dev/null -w '%{http_code}' -H 'content-type: application/json' -d '{\"password\":\"$pw\"}' http://$ip:47802/login | grep -qx 204 && curl -s -b /tmp/j http://$ip:47802/ | grep -q 'const HERE = \"lan\"'"
    ok "the service is hardened (no new privileges, system read-only)" "systemctl show zrzur-cafe-server -p NoNewPrivileges | grep -qx NoNewPrivileges=yes && systemctl show zrzur-cafe-server -p ProtectSystem | grep -qx ProtectSystem=strict"
    ;;
crash)
    p1=$(pgrep -x zrzur-cafe-box)
    kill -9 "$p1"
    ok "box killed: systemd starts it again" "wait_for '[ -n \"\$(pgrep -x zrzur-cafe-box)\" ] && [ \"\$(pgrep -x zrzur-cafe-box)\" != $p1 ] && listening 47801' 30"
    ok "and its voice server" "wait_for 'listening 7880' 20"
    l1=$(pgrep -x livekit-server)
    kill -9 "$l1"
    ok "voice server killed: the box starts it again" "wait_for '[ -n \"\$(pgrep -x livekit-server)\" ] && [ \"\$(pgrep -x livekit-server)\" != $l1 ] && listening 7880' 40"
    ;;
seed)
    # something of the café's own, to find again after an update
    k=$(key)
    ok "the owner adds a room" "curl -sf -o /dev/null -H 'x-owner: $k' -H 'content-type: application/json' -d '{\"name\":\"Kept after update\"}' http://127.0.0.1:47802/api/rooms"
    ;;
kept)
    k=$(key)
    pw=$(cat /etc/zrzur-cafe-server/owner-password)
    ok "after the update the café's room is still there" "curl -sf -H 'x-owner: $k' http://127.0.0.1:47802/api/state | grep -q 'Kept after update'"
    ok "and the owner password still signs in" "curl -s -o /dev/null -w '%{http_code}' -H 'content-type: application/json' -d '{\"password\":\"$pw\"}' http://$ip:47802/login | grep -qx 204"
    ;;
removed)
    ok "service gone" "! systemctl is-active --quiet zrzur-cafe-server && ! listening 47801"
    ok "voice server gone" "! pgrep -x livekit-server"
    ok "programs gone" "[ ! -e /opt/zrzur-cafe-server/zrzur-cafe-box ]"
    ok "the café's data kept" "[ -s /var/lib/zrzur-cafe/cafe.db ]"
    ;;
purged)
    ok "data removed" "[ ! -e /var/lib/zrzur-cafe ]"
    ok "password removed" "[ ! -e /etc/zrzur-cafe-server ]"
    ok "user removed" "! getent passwd zrzur-cafe"
    ;;
esac
echo "fails=$fails"
