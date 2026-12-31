#!/usr/bin/env bash
# Checks the $TARGET Linux packages from dist/ on an Ubuntu runner of the
# target's architecture: the portable archive's three programs (run-programs.sh)
# and its receive service (check-service-change.sh changes it in place,
# check-service-update.sh updates one of an earlier release), then the .deb
# installed with apt (files, links, desktop entries, icons, the apt package
# marker, the programs through /usr/bin, the disabled unit and the receive
# service on it) and removed, then the .rpm installed with dnf in a Fedora
# container (rpm -V, the yum marker, qconvoy --version) and removed. Run from
# the repository root.
set -euo pipefail

# Fedora 44, multi-architecture index.
fedora=fedora:44@sha256:15da97ed9aa94dd3d92c3925eb89520f6c80e07ea7ee24cba848d1f8b6912b3e

fail() {
    echo "FAIL: $1" >&2
    exit 1
}
deb=$(ls dist/qconvoy-*-"$TARGET".deb)
rpm=$(ls dist/qconvoy-*-"$TARGET".rpm)
version=${deb#dist/qconvoy-}
version=${version%-"$TARGET".deb}

sudo apt-get -o Acquire::Retries=5 update
sudo apt-get -o Acquire::Retries=5 install -y --no-install-recommends \
    xvfb xauth desktop-file-utils libgtk-4-1

work=$(mktemp -d)
tar -xzf dist/qconvoy-*-"$TARGET"-portable.tar.gz -C "$work"
[ -f "$work/qconvoy/portable.txt" ] || fail "the portable archive holds no portable.txt"
.github/scripts/run-programs.sh "$work/qconvoy"

# Sends a file over loopback to the running service on port $2 with the
# sender key it exported, using the qconvoy at $1; the file must land and a
# stop must end the service with status 0 and the log's last line.
service_round() {
    systemctl is-active --quiet qconvoy-receive.service || fail "qconvoy-receive.service is not running"
    sudo install -m 600 -o "$(id -u)" /etc/qconvoy/sender.key "$work/sender.key"
    echo "mock report" >"$work/mock-report.txt"
    "$1" send --peer "127.0.0.1:$2" --key-file "$work/sender.key" --outbox "$work/outbox" \
        "$work/mock-report.txt"
    sudo test -f /var/lib/qconvoy/landing/mock-report.txt || fail "the sent file did not land"
    sudo systemctl stop qconvoy-receive.service
    [ "$(systemctl show -p ExecMainStatus --value qconvoy-receive.service)" = 0 ] \
        || fail "the service stopped with status $(systemctl show -p ExecMainStatus --value qconvoy-receive.service)"
    sudo tail -n 1 /var/log/qconvoy/qconvoy.log | grep -q 'stopped, exit code 0$' \
        || fail "the service log does not end with a clean stop"
}

# From the archive, under /tmp, which root does not own: the service runs a
# root-owned copy in /usr/local/bin, which service remove deletes.
sudo "$work/qconvoy/qconvoy" service install --generate-key --start --port 7715
grep -qx 'ExecStart=/usr/local/bin/qconvoy receive --settings /etc/qconvoy' \
    /etc/systemd/system/qconvoy-receive.service || fail "the written unit does not start /usr/local/bin/qconvoy"
cmp -s /usr/local/bin/qconvoy "$work/qconvoy/qconvoy" || fail "/usr/local/bin/qconvoy is not the archive's"
[ "$(stat -c '%U %a' /usr/local/bin/qconvoy)" = "root 755" ] || fail "/usr/local/bin/qconvoy is not root 0755"
[ "$(sudo stat -c '%U %a' /etc/qconvoy/receive.key)" = "qconvoy 600" ] || fail "receive.key is not qconvoy 0600"
service_round "$work/qconvoy/qconvoy" 7715
sudo "$work/qconvoy/qconvoy" service remove
for path in /usr/local/bin/qconvoy /etc/systemd/system/qconvoy-receive.service /etc/sysusers.d/qconvoy.conf; do
    [ ! -e "$path" ] || fail "service remove left $path"
done
! systemctl is-enabled --quiet qconvoy-receive.service 2>/dev/null || fail "service remove left the unit enabled"
sudo test -f /etc/qconvoy/receive.key || fail "service remove deleted the key"
kept=$(sudo "$work/qconvoy/qconvoy" fingerprint --key-file /etc/qconvoy/receive.key)
sudo "$work/qconvoy/qconvoy" service install --generate-key --port 7715 --allow 192.0.2.1
sudo "$work/qconvoy/qconvoy" service remove
lines=$(sudo "$work/qconvoy/qconvoy" service install --generate-key --port 7715)
grep -qx 'kept the existing allow list in /etc/qconvoy/qconvoy.toml' <<<"$lines" \
    || fail "a reinstall did not say it kept the allow list"
sudo grep -qxF 'allow = ["192.0.2.1"]' /etc/qconvoy/qconvoy.toml || fail "a reinstall dropped the allow list"
for key in receive.key sender.key; do
    [ "$(sudo "$work/qconvoy/qconvoy" fingerprint --key-file "/etc/qconvoy/$key")" = "$kept" ] \
        || fail "a reinstall changed $key"
done
sudo "$work/qconvoy/qconvoy" service remove
sudo rm -rf /etc/qconvoy /var/lib/qconvoy "$work/outbox"
echo "PASS: the archive's qconvoy installed the service with a copy in /usr/local/bin, a file landed, it stopped with status 0, service remove deleted the copy and the unit, and a reinstall kept the key and the allow list"

.github/scripts/check-service-change.sh "$work/qconvoy/qconvoy"
.github/scripts/check-service-update.sh "$work/qconvoy/qconvoy"

echo "--- $deb"
dpkg-deb --info "$deb"
sudo apt-get install -y --no-install-recommends "./$deb"
dpkg-query -W -f '${Version}\n' qconvoy | grep -qxF "${version//-/\~}-1" \
    || fail "package version is not ${version//-/\~}-1"
for b in qconvoy qconvoy-send qconvoy-receive; do
    [ "$(readlink "/usr/bin/$b")" = "/opt/qconvoy/$b" ] || fail "/usr/bin/$b does not link to /opt/qconvoy/$b"
done
[ "$(cat /opt/qconvoy/package.txt)" = apt ] || fail "/opt/qconvoy/package.txt does not name apt"
for marker in portable.txt qconvoy.toml; do
    [ ! -e "/opt/qconvoy/$marker" ] || fail "the package holds $marker"
done
[ -f /opt/qconvoy/guide.html ] || fail "the package holds no guide.html"
for program in Send:qconvoy-send:qconvoy Receive:qconvoy-receive:qconvoy-receive; do
    IFS=: read -r id binary icon <<<"$program"
    entry=/usr/share/applications/io.github.ajdailey.qconvoy.$id.desktop
    desktop-file-validate "$entry"
    grep -qx "Name=QConvoy $id" "$entry" || fail "$entry lacks Name=QConvoy $id"
    grep -qx "StartupWMClass=$binary" "$entry" || fail "$entry lacks StartupWMClass=$binary"
    grep -qx "Icon=$icon" "$entry" || fail "$entry lacks Icon=$icon"
    ! grep -q '^StartupNotify' "$entry" || fail "$entry sets StartupNotify"
    for size in 16 22 24 32 48 64 128 256 512; do
        [ -f "/usr/share/icons/hicolor/${size}x${size}/apps/$icon.png" ] || fail "no ${size}x${size} $icon icon"
    done
    [ -f "/usr/share/icons/hicolor/scalable/apps/$icon.svg" ] || fail "no scalable $icon icon"
done
.github/scripts/run-programs.sh /usr/bin
[ -f /usr/lib/systemd/system/qconvoy-receive.service ] || fail "the package installs no unit"
! systemctl is-enabled --quiet qconvoy-receive.service 2>/dev/null || fail "the package enabled the unit"
.github/scripts/check-service-change.sh /usr/bin/qconvoy
# The package's service takes no change from another qconvoy.
sudo qconvoy service install --generate-key
cp /usr/bin/qconvoy "$work/other-qconvoy"
echo mock >>"$work/other-qconvoy"
before=$(sha256sum /usr/bin/qconvoy /usr/lib/systemd/system/qconvoy-receive.service)
code=0
said=$(sudo "$work/other-qconvoy" service install --allow 192.0.2.1 2>&1) || code=$?
if [ "$code" != 1 ] || ! grep -q 'runs /usr/bin/qconvoy of the installed package.*nothing was changed' <<<"$said"; then
    fail "another qconvoy exited $code over the package's service: $said"
fi
[ "$(sha256sum /usr/bin/qconvoy /usr/lib/systemd/system/qconvoy-receive.service)" = "$before" ] \
    || fail "another qconvoy changed a packaged file"
[ ! -e /usr/local/bin/qconvoy ] || fail "another qconvoy wrote /usr/local/bin/qconvoy"
sudo qconvoy service remove
sudo rm -rf /etc/qconvoy /var/lib/qconvoy
sudo qconvoy service install --generate-key --start --port 7716
[ ! -e /etc/systemd/system/qconvoy-receive.service ] || fail "service install wrote a unit beside the package's"
service_round /usr/bin/qconvoy 7716
sudo systemctl start qconvoy-receive.service
sudo apt-get remove -y qconvoy
for path in /opt/qconvoy /usr/bin/qconvoy /usr/share/applications/io.github.ajdailey.qconvoy.Send.desktop /etc/qconvoy/service-files; do
    [ ! -e "$path" ] || fail "$path remains after removal"
done
! systemctl is-active --quiet qconvoy-receive.service || fail "the service runs after the package removal"
sudo test -f /etc/qconvoy/qconvoy.toml || fail "the package removal deleted /etc/qconvoy"
echo "PASS: $deb installed, ran and removed cleanly"

echo "--- $rpm"
docker run --rm -v "$PWD/dist:/dist:ro" -e RPM="/$rpm" "$fedora" sh -euc '
  rpm -qip "$RPM"
  rpm -qp --requires --recommends "$RPM"
  dnf install -y -q "$RPM"
  rpm -V qconvoy
  test "$(cat /opt/qconvoy/package.txt)" = yum
  /usr/bin/qconvoy --version
  test ! -e /opt/qconvoy/portable.txt
  dnf remove -y -q qconvoy
  test ! -e /opt/qconvoy && test ! -e /usr/bin/qconvoy
'
echo "PASS: $rpm installed with dnf on Fedora 44, ran qconvoy --version and removed cleanly"
