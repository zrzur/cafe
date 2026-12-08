#!/bin/bash
# Checks a running install on a Mac (as root): check.sh <phase> [voice_probe]
# Prints PASS/FAIL lines; exits 1 if any failed.
phase=${1:-installed}
probe=${2:-}
fails=0
ok() { if eval "$2" >/dev/null 2>&1; then echo "PASS  $1"; else echo "FAIL  $1"; fails=$((fails+1)); fi; }
wait_for() { for _ in $(seq 1 "$2"); do eval "$1" >/dev/null 2>&1 && return 0; sleep 1; done; return 1; }
listening() { lsof -nP -iTCP:"$1" -sTCP:LISTEN | grep -q .; }
listening_lan() { lsof -nP -iTCP:"$1" -sTCP:LISTEN | grep -qE '\*:'"$1"'|0\.0\.0\.0:'"$1"; }
running() { launchctl print system/com.zrzur.cafe-server 2>/dev/null | grep -q 'state = running'; }
user_of() { ps -axo user=,comm= | awk -v p="$1" '$2 ~ p"$" {print $1}' | head -n 1; }
key() { curl -s http://127.0.0.1:47802/ | sed -n 's/.*const KEY = "\([^"]*\)".*/\1/p'; }
data="/Library/Application Support/ZrzurCafe"
etc=/usr/local/etc/zrzur-cafe-server
ip=$(ifconfig | awk '/inet /{print $2}' | grep -v '^127\.' | head -n 1)

case $phase in
installed)
    ok "service is running" "wait_for running 20"
    ok "service starts with the Mac" "[ -f /Library/LaunchDaemons/com.zrzur.cafe-server.plist ] && ! launchctl print-disabled system | grep -q '\"com.zrzur.cafe-server\" => disabled'"
    ok "runs as _zrzurcafe, not root" "wait_for '[ \"\$(user_of zrzur-cafe-box)\" = _zrzurcafe ]' 10"
    ok "LiveKit runs as _zrzurcafe too" "wait_for '[ \"\$(user_of livekit-server)\" = _zrzurcafe ]' 20"
    ok "players' port 47801 listens" "wait_for 'listening 47801' 20"
    ok "voice port 7880 listens" "wait_for 'listening 7880' 20"
    ok "owner screen listens on the network (a password is set)" "wait_for 'listening_lan 47802' 10"
    ok "data owned by the service" "[ \"\$(stat -f %Su \"$data/cafe.db\")\" = _zrzurcafe ]"
    ok "data folder closed to others" "[ \"\$(stat -f %Lp \"$data\")\" = 750 ]"
    ok "first password kept for root only" "[ \"\$(stat -f %Lp $etc/owner-password)\" = 600 ] && [ \$(wc -c < $etc/owner-password) -ge 17 ]"
    ok "log file written" "grep -q 'players connect on port 47801' /Library/Logs/ZrzurCafe/box.log"
    ok "the box answers players looking for it (UDP 47800)" "python3 -c \"import socket;s=socket.socket(socket.AF_INET,socket.SOCK_DGRAM);s.settimeout(3);s.sendto(b'ZRZUR-CAFE?1',('127.0.0.1',47800));d=s.recv(512);assert b'cafe' in d\""
    k=$(key)
    ok "owner screen opens on the Mac itself" "[ \${#k} -gt 10 ]"
    ok "owner state answers, voice up" "curl -sf -H 'x-owner: $k' http://127.0.0.1:47802/api/state | python3 -c 'import json,sys;assert json.load(sys.stdin)[\"voice_up\"]'"
    if [ -n "$ip" ]; then
        ok "another device sees only the sign-in page" "curl -s http://$ip:47802/ | grep -q /login && ! curl -s http://$ip:47802/ | grep -q '$k'"
        pw=$(cat $etc/owner-password)
        ok "wrong password refused" "[ \$(curl -s -o /dev/null -w '%{http_code}' -H 'content-type: application/json' -d '{\"password\":\"wrong-pass\"}' http://$ip:47802/login) = 401 ]"
        ok "the printed password signs in" "curl -s -o /dev/null -w '%{http_code}' -H 'content-type: application/json' -d '{\"password\":\"$pw\"}' http://$ip:47802/login | grep -qx 204"
    fi
    if [ -n "$probe" ]; then
        ok "voice: a tone through the installed voice server is heard" "\"$probe\" \"$data/cafe.db\""
    fi
    ;;
crash)
    p1=$(pgrep -x zrzur-cafe-box)
    kill -9 "$p1"
    ok "box killed: launchd starts it again" "wait_for '[ -n \"\$(pgrep -x zrzur-cafe-box)\" ] && [ \"\$(pgrep -x zrzur-cafe-box)\" != $p1 ] && listening 47801' 30"
    ok "and its voice server" "wait_for 'listening 7880' 30"
    l1=$(pgrep -x livekit-server)
    kill -9 "$l1"
    ok "voice server killed: the box starts it again" "wait_for '[ -n \"\$(pgrep -x livekit-server)\" ] && [ \"\$(pgrep -x livekit-server)\" != $l1 ] && listening 7880' 40"
    ;;
seed)
    k=$(key)
    ok "the owner adds a room" "curl -sf -o /dev/null -H 'x-owner: $k' -H 'content-type: application/json' -d '{\"name\":\"Kept after update\"}' http://127.0.0.1:47802/api/rooms"
    ;;
kept)
    ok "service back after the update" "wait_for running 20 && wait_for 'listening 47801' 20"
    k=$(key)
    ok "after the update the café's room is still there" "curl -sf -H 'x-owner: $k' http://127.0.0.1:47802/api/state | grep -q 'Kept after update'"
    if [ -n "$ip" ]; then
        pw=$(cat $etc/owner-password)
        ok "and the owner password still signs in" "curl -s -o /dev/null -w '%{http_code}' -H 'content-type: application/json' -d '{\"password\":\"$pw\"}' http://$ip:47802/login | grep -qx 204"
    fi
    ;;
removed)
    ok "service gone" "! running && ! listening 47801"
    ok "voice server gone" "wait_for '! pgrep -x livekit-server' 10"
    ok "programs gone" "[ ! -e /usr/local/zrzur-cafe-server/zrzur-cafe-box ]"
    ok "the café's data kept" "[ -s \"$data/cafe.db\" ]"
    ;;
purged)
    ok "data gone" "[ ! -e \"$data\" ]"
    ok "password gone" "[ ! -e $etc ]"
    ok "the service's user gone" "! dscl . -read /Users/_zrzurcafe"
    ;;
esac
[ "$fails" -eq 0 ]
