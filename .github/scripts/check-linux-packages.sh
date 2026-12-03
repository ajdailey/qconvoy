#!/usr/bin/env bash
# Checks the $TARGET Linux packages from dist/ on an Ubuntu runner of the
# target's architecture: the portable archive's three programs (run-programs.sh),
# then the .deb installed with apt (files, links, desktop entries, icons, the
# apt package marker, the programs through /usr/bin) and removed, then the
# .rpm installed with dnf in a Fedora container (rpm -V, the yum marker,
# qconvoy --version) and removed. Run from the repository root.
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
sudo apt-get remove -y qconvoy
for path in /opt/qconvoy /usr/bin/qconvoy /usr/share/applications/io.github.ajdailey.qconvoy.Send.desktop; do
    [ ! -e "$path" ] || fail "$path remains after removal"
done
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
