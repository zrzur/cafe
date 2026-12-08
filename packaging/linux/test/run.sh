#!/bin/bash
# Full test of a Linux package in a systemd container, from the host:
#   packaging/linux/test/run.sh <image> <deb|tar> <packages folder> [voice_probe]
# image: zrzur-cafe-systemd:ubuntu24 or :debian12 (built from test/Dockerfile).
# voice_probe: the Linux build of `cargo build --release --example voice_probe`;
# it sends a tone through the installed box's voice server and must hear it.
set -u
image=$1 kind=$2 pkgs=$3 probe=${4:-}
# Git Bash on Windows: no path rewriting, and Docker wants E:/... paths
export MSYS_NO_PATHCONV=1
here=$(cd "$(dirname "$0")" && (pwd -W 2>/dev/null || pwd))
name=zrzur-cafe-test
fails=0
docker rm -f $name >/dev/null 2>&1
MSYS_NO_PATHCONV=1 docker run -d --name $name --privileged --cgroupns=host \
    -v /sys/fs/cgroup:/sys/fs/cgroup:rw --tmpfs /run --tmpfs /run/lock \
    -v "$pkgs":/pkg:ro -v "$here":/t:ro ${probe:+-v "$probe":/probe:ro} \
    "$image" >/dev/null || exit 1
sleep 4
ex() { docker exec $name bash -c "$1"; }
phase() { out=$(ex "bash /t/check.sh $1"); echo "$out" | grep -v '^fails='; f=$(echo "$out" | sed -n 's/^fails=//p'); fails=$((fails + ${f:-1})); }
install() {
    if [ "$kind" = deb ]; then ex "apt-get update -qq >/dev/null; apt-get install -y -qq /pkg/*.deb >/tmp/install.log 2>&1" || { ex "tail -20 /tmp/install.log"; return 1; }
    else ex "cd /tmp && rm -rf zc && mkdir zc && tar -xzf /pkg/*.tar.gz -C zc && cd zc/* && ./install.sh >/tmp/install.log 2>&1" || { ex "tail -20 /tmp/install.log"; return 1; }; fi
}
remove() {
    if [ "$kind" = deb ]; then ex "apt-get $1 -y -qq zrzur-cafe-server >/tmp/remove.log 2>&1"
    else ex "cd /tmp/zc/* && ./uninstall.sh $([ "$1" = purge ] && echo --purge) >/tmp/remove.log 2>&1"; fi
}
echo "== $image, $kind: $(ex '. /etc/os-release; echo $PRETTY_NAME')"
install && echo "PASS  installs" || { echo "FAIL  installs"; fails=$((fails+1)); }
ex "head -c 0 /etc/zrzur-cafe-server/owner-password" && echo "      first owner password written (not shown)"
phase installed
if [ -n "$probe" ]; then
    ex "/probe /var/lib/zrzur-cafe/cafe.db" && echo "      (voice checked on the Linux box)" || fails=$((fails+1))
fi
phase crash
phase seed
install && echo "PASS  installs again over itself (update)" || { echo "FAIL  update"; fails=$((fails+1)); }
ex "bash /t/check.sh installed >/dev/null"
phase kept
remove remove; sleep 2
phase removed
remove purge; sleep 1
phase purged
echo "DONE  $image $kind: $fails failed"
docker rm -f $name >/dev/null 2>&1
exit $fails
