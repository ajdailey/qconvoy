#!/usr/bin/env bash
# Updates the receive service of release 0.1.0 with the $TARGET qconvoy at $1,
# which must have no service installed. The release has other unit files here.
# A failed update and one killed after the stop, after the program and unit
# files, and after the settings leave the old service complete or the new one;
# SIGTERM and SIGINT do not cut one short. Each time a file lands afterward.
# Removes the service and its folders at the end. Downloads the release.
set -euo pipefail

qconvoy=$1
work=$(mktemp -d)
# shellcheck source=service-helpers.sh
. .github/scripts/service-helpers.sh
copy=/usr/local/bin/qconvoy
landing=/var/lib/qconvoy/landing

old=0.1.0
case $TARGET in
linux-x86_64) sha=38a640356d4c75c3c1239c5481f636bc015daaa59d7c2cf8b3bd5cdb3442143b ;;
linux-aarch64) sha=b6e685f071e21f6b0b5cead8f5f80030af0c137ce051f76babeff9e1c2260c6b ;;
*) fail "no release for $TARGET" ;;
esac
curl -fsSL --retry 5 -o "$work/old.tar.gz" \
    "https://github.com/ajdailey/qconvoy/releases/download/v$old/qconvoy-$old-$TARGET-portable.tar.gz"
echo "$sha  $work/old.tar.gz" | sha256sum -c -
mkdir "$work/old"
tar -xzf "$work/old.tar.gz" -C "$work/old"
# The version query runs the installed program, so its folders must be root's.
sudo chown root / /usr /usr/local /usr/local/bin
sudo chmod go-w / /usr /usr/local /usr/local/bin
new=$("$qconvoy" --version)
new=${new#qconvoy }

# Installs the service of the old release on port 7730, and stores its files
# in $before.
old_service() {
    sudo "$work/old/qconvoy/qconvoy" service install --generate-key --start --port 7730
    echo '# mock older line' | sudo tee -a /etc/systemd/system/$unit /etc/sysusers.d/qconvoy.conf >/dev/null
    printf '[Service]\nNice=5\n' | sudo install -D -m 644 /dev/stdin /etc/systemd/system/$unit.d/mock-own.conf
    sudo systemctl daemon-reload
    cmp "$copy" "$work/old/qconvoy/qconvoy"
    before=$(installed)
}

remove_service() {
    sudo "$qconvoy" service remove
    sudo rm -rf $etc /var/lib/qconvoy /etc/systemd/system/$unit.d "$work/outbox"
    sudo systemctl daemon-reload
}

# The service has the old release's program, unit files and settings.
is_old() {
    [ "$(installed)" = "$before" ] || fail "$1 left other files than the old release's"
    receives 7730 $landing
}

# The service has the new program and unit files.
is_new() {
    cmp "$copy" "$qconvoy" || fail "$1 did not update $copy"
    [ "$(stat -c '%U:%G %a' $copy)" = "root:root 755" ] || fail "$copy is not root 0755"
    ! grep -q 'mock older line' /etc/systemd/system/$unit /etc/sysusers.d/qconvoy.conf \
        || fail "$1 kept an old unit file"
    [ "$(systemctl show -p Nice --value $unit)" = 5 ] || fail "$1 dropped the administrator's drop-in"
    [ "$(systemctl show -p NeedDaemonReload --value $unit)" = no ] || fail "$1 did not reload the unit"
    sudo cmp "/proc/$(systemctl show -p MainPID --value $unit)/exe" "$qconvoy" \
        || fail "the running service is not the new program"
}

# systemctl on PATH: at the subcommand $AT, once, it sends $SIG to the qconvoy
# that called it. SIGKILL is sent when the subcommand is done, the others
# before it.
mkdir "$work/bin"
cat >"$work/bin/systemctl" <<'SHIM'
#!/bin/sh
real=/usr/bin/systemctl
if [ "$1" != "$AT" ] || [ -e "$SENT" ]; then exec "$real" "$@"; fi
: >"$SENT"
if [ "$SIG" = KILL ]; then
    "$real" "$@"
    kill -s KILL "$PPID"
else
    kill -s "$SIG" "$PPID"
    exec "$real" "$@"
fi
SHIM
chmod 755 "$work/bin/systemctl"

# Later service install commands get signal $1 at systemctl $2.
signal_at() {
    sudo rm -f "$work/sent"
    via=(env "PATH=$work/bin:/usr/sbin:/usr/bin:/sbin:/bin" "SIG=$1" "AT=$2" "SENT=$work/sent")
}

old_service
toml=$(sudo sha256sum $etc/qconvoy.toml)
change 0
says "updated $copy from $old to $new"
says "updated /etc/systemd/system/$unit"
says 'restarted the receive service'
is_new "an update"
[ "$(sudo sha256sum $etc/qconvoy.toml)" = "$toml" ] || fail "an update alone changed qconvoy.toml"
receives 7730 $landing
before=$(installed)
running=$(systemctl show -p MainPID --value $unit)
change 0
says 'nothing was changed'
said=$(sudo $copy service install 2>&1)
says 'nothing was changed'
[ "$(systemctl show -p MainPID --value $unit)" = "$running" ] || fail "the same program restarted the service"
[ "$(installed)" = "$before" ] || fail "the same program changed a file"
remove_service
[ ! -e $copy ] || fail "service remove left $copy"
echo "PASS: service install updated release $old to $new, a file landed, and the same program changed nothing"

old_service
printf '#!/bin/sh\ntouch %s/ran\necho qconvoy 9.9.9\n' "$work" >"$work/mock"
sudo chmod g+w /usr/local/bin
sudo cp --remove-destination "$work/mock" "$copy"
sudo chmod 755 "$copy"
change 0
says "updated $copy from an unknown version to $new"
[ ! -e "$work/ran" ] || fail "service install ran a program a group can change"
sudo chmod g-w /usr/local/bin
is_new "an update in a group-writable folder"
remove_service
echo "PASS: service install replaced a program in a group-writable folder without running it"

old_service
hold_port 7731
change 1 --port 7731 --allow 192.0.2.1 --new-key
kill $busy
says 'the old program and settings are back and the service runs'
is_old "a failed update"
echo "PASS: an update to a port in use brought the old program, unit files, settings and key back"

for at in stop daemon-reload; do
    signal_at KILL $at
    change 137 --allow 192.0.2.1 --new-key
    via=()
    ! sudo test -e $etc/qconvoy.toml || fail "a kill at $at left a qconvoy.toml to start on"
    ! systemctl is-active --quiet $unit || fail "the service runs after a kill at $at"
    if [ $at = stop ]; then want=$work/old/qconvoy/qconvoy; else want=$qconvoy; fi
    cmp $copy "$want" || fail "the kill at $at was not at the step it names"
    # A refused option: this run undoes the change and makes none.
    change 2 --landing /home/mock
    says 'its old settings are back, and the service was started'
    is_old "undoing an update killed at $at"
done
signal_at KILL start
change 137 --allow 127.0.0.1
via=()
change 0
says "deleted $etc/service-change"
is_new "an update killed at its start"
receives 7730 $landing
sudo grep -qxF 'allow = ["127.0.0.1"]' $etc/qconvoy.toml || fail "the killed update lost its allow list"
remove_service
echo "PASS: the next service install undid an update killed at the stop and after the program, and kept one killed after its settings"

for sig in TERM INT; do
    old_service
    signal_at $sig stop
    change 0 --allow 192.0.2.1
    via=()
    test -e "$work/sent" || fail "SIG$sig was not sent"
    says 'restarted the receive service'
    is_new "an update that got SIG$sig"
    code=0
    send 7730 --retry-for 1 || code=$?
    [ "$code" != 0 ] || fail "the updated service took a file from an address that is not in its list"
    remove_service
done
sudo rm -rf "$work"
echo "PASS: SIGTERM and SIGINT did not cut an update short, and the updated service refused an address outside its allow list"
