#!/usr/bin/env bash
# Changes the receive service in place with the qconvoy at $1, which must have
# no service installed: the port only, the allow list only, the landing folder,
# then the key, with every other setting kept and a file landing after each.
# The same values keep the service's process. A port in use exits 1 with the
# old files and service back, and a refused landing folder exits 2 before
# anything stops. A stopped service stays stopped, and a change cut short is
# undone by the next run. Removes the service and its folders at the end.
set -euo pipefail

qconvoy=$1
unit=qconvoy-receive.service
etc=/etc/qconvoy
new_landing=/srv/qconvoy-check/in
work=$(mktemp -d)
sent=0

fail() {
    echo "FAIL: $1" >&2
    exit 1
}

# Runs service install with the arguments after $1 into $said; it must exit $1.
change() {
    local want=$1 code=0
    shift
    said=$(sudo "$qconvoy" service install "$@" 2>&1) || code=$?
    echo "$said"
    [ "$code" = "$want" ] || fail "service install $* exited $code, expected $want"
    ! sudo test -e $etc/service-change || fail "service install $* left $etc/service-change"
}

says() {
    grep -qF -- "$1" <<<"$said" || fail "service install did not say: $1"
}

pid() {
    systemctl show -p MainPID --value $unit
}

# Every installed file with its owner, mode and hash.
installed() {
    sudo find $etc /etc/systemd/system/$unit.d -type f -exec stat -c '%n %U:%G %a' {} + -exec sha256sum {} + 2>/dev/null | sort
    systemctl is-enabled $unit || true
}

# The service runs on port $1 and a file sent to it lands in $2.
receives() {
    systemctl is-active --quiet $unit || fail "$unit is not running"
    sent=$((sent + 1))
    sudo install -m 600 -o "$(id -u)" $etc/sender.key "$work/sender.key"
    echo "mock $sent" >"$work/mock-$sent.txt"
    "$qconvoy" send --peer "127.0.0.1:$1" --key-file "$work/sender.key" --outbox "$work/outbox" "$work/mock-$sent.txt"
    sudo test -f "$2/mock-$sent.txt" || fail "mock-$sent.txt did not land in $2"
}

fingerprint() {
    sudo "$qconvoy" fingerprint --key-file "$etc/$1"
}

landing=/var/lib/qconvoy/landing
sudo "$qconvoy" service install --generate-key --start --port 7720 --allow 127.0.0.1
sudo sed -i 's/^\[receive\]$/&\nmax_file_size = 4096/' $etc/qconvoy.toml
key=$(fingerprint receive.key)

before=$(sudo cat $etc/qconvoy.toml)
change 0 --port 7721
says 'changed the port from 7720 to 7721'
says 'restarted the receive service'
[ "$(sudo cat $etc/qconvoy.toml | sort)" = "$(sort <<<"${before/:7720/:7721}")" ] || fail "a port change changed another setting"
receives 7721 $landing

change 0 --allow 127.0.0.1,192.0.2.1
says 'changed the allow list from 127.0.0.1 to 127.0.0.1, 192.0.2.1'
sudo grep -qx 'max_file_size = 4096' $etc/qconvoy.toml || fail "an allow list change dropped max_file_size"
receives 7721 $landing

change 0 --landing $new_landing
says "changed the landing folder from $landing to $new_landing"
says 'the record of landed files starts over'
sudo test -f $landing/mock-1.txt || fail "a landing folder change deleted a landed file"
landing=$new_landing
receives 7721 $landing
[ "$(fingerprint receive.key)" = "$key" ] || fail "a change without a key option changed the key"

change 0 --new-key
says "replaced the key in $etc/receive.key, fingerprint $key; senders need the new key in $etc/sender.key"
[ "$(fingerprint receive.key)" != "$key" ] || fail "--new-key kept the key"
[ "$(fingerprint receive.key)" = "$(fingerprint sender.key)" ] || fail "sender.key does not match receive.key"
receives 7721 $landing
echo "PASS: service install changed the port, the allow list, the landing folder and the key one at a time"

running=$(pid)
before=$(installed)
change 0
says 'nothing was changed'
change 0 --port 7721 --landing $landing --allow 192.0.2.1,127.0.0.1 --generate-key --start
says 'nothing was changed'
change 2 --port 7722 --landing /home/mock
says 'nothing was changed'
[ "$(pid)" = "$running" ] || fail "service install without a change restarted the service"
[ "$(installed)" = "$before" ] || fail "service install without a change wrote a file"
echo "PASS: the same values and a refused landing folder kept process $running"

python3 -I -c '
import signal, socket
s = socket.socket()
s.bind(("0.0.0.0", 7722))
s.listen()
print("bound", flush=True)
signal.pause()
' >"$work/busy" &
busy=$!
timeout 30 sh -c "until grep -q bound '$work/busy'; do sleep 0.1; done" || fail "port 7722 was not bound"
change 1 --port 7722 --landing /srv/qconvoy-check/other --new-key --allow ::/0
kill $busy
says 'the changed service is not running'
says 'the old settings are back and the service runs'
says 'bind 0.0.0.0:7722'
[ "$(installed)" = "$before" ] || fail "a failed change left other files"
says '/srv/qconvoy-check/other stays'
receives 7721 $landing
echo "PASS: a change to a port in use exited 1 with the old settings, key and service back"

sudo systemctl stop $unit
change 0 --port 7723
says 'is stopped, as before'
! systemctl is-active --quiet $unit || fail "a change started the stopped service"
change 0 --start
receives 7723 $landing

# What a change leaves when its process ends after it stopped the service.
before=$(installed)
sudo systemctl stop $unit
sudo install -d -m 700 $etc/service-change
sudo touch $etc/service-change/active
sudo mv $etc/qconvoy.toml $etc/service-change/
change 0
says 'did not finish; its old settings are back, and the service was started'
[ "$(installed)" = "$before" ] || fail "undoing a change cut short left other files"
receives 7723 $landing

sudo "$qconvoy" service remove
[ ! -e /etc/systemd/system/$unit.d ] || fail "service remove left the drop-in of the changed landing folder"
sudo rm -rf $etc /var/lib/qconvoy /srv/qconvoy-check "$work"
echo "PASS: a stopped service stayed stopped, and service install undid a change that was cut short"
