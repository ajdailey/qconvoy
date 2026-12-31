# Sourced by check-service-change.sh and check-service-update.sh, which set
# $qconvoy, the program to run, and $work, a folder of their own.
# shellcheck shell=bash disable=SC2154

unit=qconvoy-receive.service
etc=/etc/qconvoy
sent=0
# What service install runs through, such as an env with another PATH.
via=()

fail() {
    echo "FAIL: $1" >&2
    exit 1
}

# Runs service install with the arguments after $1 into $said; it must exit $1
# and leave nothing of a change, unless it is killed (137).
change() {
    local want=$1 code=0
    shift
    said=$(sudo "${via[@]}" "$qconvoy" service install "$@" 2>&1) || code=$?
    echo "$said"
    [ "$code" = "$want" ] || fail "service install $* exited $code, expected $want"
    [ "$want" = 137 ] || clean
}

says() {
    grep -qF -- "$1" <<<"$said" || fail "service install did not say: $1"
}

# Nothing of a change is left beside the installed files.
clean() {
    ! sudo test -e $etc/service-change || fail "service install left $etc/service-change"
    [ -z "$(sudo find /usr/local/bin -name '.qconvoy.*')" ] || fail "service install left a program file in /usr/local/bin"
}

# Every installed file with its owner, mode and hash.
installed() {
    sudo find $etc /usr/local/bin/qconvoy /etc/systemd/system/$unit /etc/systemd/system/$unit.d \
        /etc/sysusers.d/qconvoy.conf /etc/tmpfiles.d/qconvoy.conf \
        -type f -exec stat -c '%n %U:%G %a' {} + -exec sha256sum {} + 2>/dev/null | sort
    systemctl is-enabled $unit || true
}

# Sends a new file to the service on port $1, with the options after it.
send() {
    local port=$1
    shift
    sent=$((sent + 1))
    sudo install -m 600 -o "$(id -u)" $etc/sender.key "$work/sender.key"
    echo "mock $sent" >"$work/mock-$sent.txt"
    "$qconvoy" send --peer "127.0.0.1:$port" --key-file "$work/sender.key" --outbox "$work/outbox" \
        "$@" "$work/mock-$sent.txt"
}

# The service runs on port $1 and a file sent to it lands in $2.
receives() {
    systemctl is-active --quiet $unit || fail "$unit is not running"
    send "$1"
    sudo test -f "$2/mock-$sent.txt" || fail "mock-$sent.txt did not land in $2"
}

# Holds port $1 in $busy, which the caller stops.
hold_port() {
    python3 -I -c '
import signal, socket, sys
s = socket.socket()
s.bind(("0.0.0.0", int(sys.argv[1])))
s.listen()
print("bound", flush=True)
signal.pause()
' "$1" >"$work/busy" &
    busy=$!
    timeout 30 sh -c "until grep -q bound '$work/busy'; do sleep 0.1; done" || fail "port $1 was not bound"
}
