#!/usr/bin/env bash
# Upgrades the receive service from a released x86_64 package to this tree's,
# with systemd running in an Ubuntu 24.04 and a Fedora 44 container. Installs
# the release's .deb or .rpm (FROM, default v0.1.0-rc1, from GitHub), runs
# `qconvoy service install --generate-key --start`, lands a file, kills a send
# part way so the staging folder holds a partial transfer, then installs
# dist/qconvoy-<version>-linux-x86_64.deb or .rpm over it. Fails unless the
# upgrade exits 0, the configuration and keys are unchanged, the service is
# the same process (the package scripts run nothing on upgrade), `qconvoy
# --version` prints the tree's version, and after a restart the service runs
# and a file lands. Prints the staging folder before the upgrade and after the
# restart. Needs Docker, gh, and scripts/package.sh linux-x86_64 run first.
set -euo pipefail
cd "$(dirname "$0")/.."
umask 022

from=${1:-v0.1.0-rc1}
[[ "$from" =~ ^v[0-9][0-9A-Za-z.-]*$ ]] || {
    echo "package-upgrade: FROM must be a release tag" >&2
    exit 2
}
ubuntu=ubuntu:24.04@sha256:168a88cc61bdd95c8f871e3903d4e0a525e340c2b28a70dadd6d1503ecc7c391
fedora=fedora:44@sha256:15da97ed9aa94dd3d92c3925eb89520f6c80e07ea7ee24cba848d1f8b6912b3e
version=$(scripts/version.sh)
new=$PWD/dist/qconvoy-$version-linux-x86_64
[[ -f "$new.deb" && -f "$new.rpm" ]] || {
    echo "package-upgrade: no $new.deb and .rpm; run scripts/package.sh linux-x86_64" >&2
    exit 2
}

work=$(mktemp -d)
cids=()
cleanup() {
    for c in "${cids[@]}"; do docker rm -f "$c" >/dev/null 2>&1 || true; done
    rm -rf "$work"
}
trap cleanup EXIT
gh release download "$from" -R ajdailey/qconvoy -D "$work" \
    -p "qconvoy-${from#v}-linux-x86_64.deb" -p "qconvoy-${from#v}-linux-x86_64.rpm"
cp "$new.deb" "$work/new.deb"
cp "$new.rpm" "$work/new.rpm"
mv "$work/qconvoy-${from#v}-linux-x86_64.deb" "$work/old.deb"
mv "$work/qconvoy-${from#v}-linux-x86_64.rpm" "$work/old.rpm"

# Runs in the container as root: PKG is the package file extension.
cat >"$work/steps.sh" <<'EOF'
set -eu
fail() { echo "FAIL: $1" >&2; exit 1; }
install_pkg() {
    if [ "$PKG" = deb ]; then
        DEBIAN_FRONTEND=noninteractive apt-get install -y -q --no-install-recommends "$1"
    else
        dnf install -y -q "$1"
    fi >/root/install.log 2>&1 || {
        cat /root/install.log >&2
        fail "installing $1 failed"
    }
}
unit=qconvoy-receive.service
staging=/var/lib/qconvoy/landing.staging
install_pkg "/pkg/old.$PKG"
echo "installed: $(qconvoy --version)"
qconvoy service install --generate-key --start
before=$(sha256sum /etc/qconvoy/qconvoy.toml /etc/qconvoy/receive.key /etc/qconvoy/sender.key)
pid=$(systemctl show -p MainPID --value "$unit")
install -m 600 /etc/qconvoy/sender.key /root/sender.key
echo "mock report" >/root/mock-1.txt
qconvoy send --peer 127.0.0.1 --key-file /root/sender.key --outbox /root/outbox /root/mock-1.txt
test -f /var/lib/qconvoy/landing/mock-1.txt || fail "the first file did not land"
head -c 2147483648 /dev/urandom >/root/large.bin
(timeout -s KILL 2 qconvoy send --peer 127.0.0.1 --key-file /root/sender.key \
    --outbox /root/outbox-large /root/large.bin) >/dev/null 2>&1 || true
echo "staging before the upgrade:"
find "$staging" -printf '  %M %u %s %P\n' | sort -k4
install_pkg "/pkg/new.$PKG"
echo "upgraded: exit 0"
after=$(sha256sum /etc/qconvoy/qconvoy.toml /etc/qconvoy/receive.key /etc/qconvoy/sender.key)
[ "$before" = "$after" ] || fail "the upgrade changed the configuration or a key"
echo "configuration and keys: unchanged"
[ "$(systemctl show -p MainPID --value "$unit")" = "$pid" ] || fail "the upgrade restarted the service"
echo "service after the upgrade: $(systemctl is-active "$unit"), same process, running $(readlink "/proc/$pid/exe")"
qconvoy --version | grep -qxF "qconvoy $VERSION" || fail "qconvoy --version prints $(qconvoy --version)"
echo "new binary: $(qconvoy --version)"
systemctl restart "$unit"
sleep 5
systemctl is-active --quiet "$unit" || {
    tail -n 20 /var/log/qconvoy/qconvoy.log >&2
    fail "the service does not run after a restart"
}
echo "service after a restart: active"
echo "staging after the restart:"
find "$staging" -printf '  %M %u %s %P\n' | sort -k4
grep -E ' (WARN|ERROR) ' /var/log/qconvoy/qconvoy.log | tail -n 5 | sed 's/^/  log: /' || true
echo "mock report 2" >/root/mock-2.txt
qconvoy send --peer 127.0.0.1 --key-file /root/sender.key --outbox /root/outbox /root/mock-2.txt
test -f /var/lib/qconvoy/landing/mock-2.txt || fail "a file sent after the upgrade did not land"
timeout -s KILL 120 qconvoy send --peer 127.0.0.1 --key-file /root/sender.key \
    --outbox /root/outbox-large /root/large.bin || echo "resend of the interrupted file: exit $?"
cmp -s /root/large.bin /var/lib/qconvoy/landing/large.bin && echo "interrupted file: landed after the upgrade"
echo "PASS"
EOF

# run NAME IMAGE PKG SETUP INIT: starts systemd in IMAGE after SETUP, runs the steps.
run() {
    local name=$1 image=$2 pkg=$3 setup=$4 init=$5 c state=
    echo "--- $name: $from -> $version"
    c=$(docker run -d --privileged --cgroupns=private --tmpfs /run --tmpfs /run/lock \
        -v "$work:/pkg:ro" "$image" sh -c "$setup >/dev/null && exec $init")
    cids+=("$c")
    for ((i = 0; i < 300; i++)); do
        state=$(docker exec "$c" systemctl is-system-running 2>/dev/null) || true
        [[ "$state" == running || "$state" == degraded ]] && break
        sleep 1
    done
    [[ "$state" == running || "$state" == degraded ]] || {
        echo "package-upgrade: systemd did not start in $name ($state)" >&2
        exit 1
    }
    docker exec -e PKG="$pkg" -e VERSION="$version" "$c" sh /pkg/steps.sh
}
run "Ubuntu 24.04" "$ubuntu" deb \
    "apt-get -q update && DEBIAN_FRONTEND=noninteractive apt-get -q install -y systemd" /lib/systemd/systemd
run "Fedora 44" "$fedora" rpm "dnf install -y -q systemd" /usr/lib/systemd/systemd
