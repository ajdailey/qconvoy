#!/usr/bin/env bash
# Unattended soak on one Linux host. A release-built receiver lands into a
# folder that a consumer empties, hashing each landed file; a send --watch is
# fed by a producer that writes each file under a dot name and renames it in.
# The sender connects through a loopback proxy, which is restarted to cut its
# connections; the receiver and the sender are restarted, alternately by
# SIGTERM and SIGKILL. Every sample interval each process's RSS, descriptors,
# threads and sockets and the folder sizes go to samples.csv. At the end the
# folder is drained and every produced file must have landed once with its
# hash. Exit 0 only when no file was lost, duplicated or corrupted, no source
# or staging file is left and no process exited unexpectedly; 1 otherwise,
# 2 for a bad parameter.
set -euo pipefail
cd "$(dirname "$0")/.."
umask 022

die() {
    echo "soak: $1" >&2
    exit 2
}

# num NAME DEFAULT: the whole number in environment variable NAME.
num() {
    local v=${!1:-$2}
    [[ "$v" =~ ^[0-9]{1,7}$ ]] || die "$1 must be a whole number"
    echo "$((10#$v))"
}

minutes=$(num QCONVOY_SOAK_MINUTES 1440)
small_per_min=$(num QCONVOY_SOAK_SMALL_PER_MIN 60)
small_max=$(num QCONVOY_SOAK_SMALL_MAX_BYTES 65536)
large_mib=$(num QCONVOY_SOAK_LARGE_MIB 256)
large_every=$(num QCONVOY_SOAK_LARGE_EVERY_MIN 10)
cut_every=$(num QCONVOY_SOAK_CUT_EVERY_MIN 7)
recv_every=$(num QCONVOY_SOAK_RECEIVER_RESTART_MIN 60)
send_every=$(num QCONVOY_SOAK_SENDER_RESTART_MIN 45)
sample_every=$(num QCONVOY_SOAK_SAMPLE_MIN 5)
drain_min=$(num QCONVOY_SOAK_DRAIN_MIN 30)
((minutes > 0 && sample_every > 0)) || die "QCONVOY_SOAK_MINUTES and QCONVOY_SOAK_SAMPLE_MIN must be over 0"

out=${QCONVOY_SOAK_OUT:-target/soak/$(date -u +%Y%m%dT%H%M%SZ)}
mkdir -p "$out"
out=$(cd "$out" && pwd)
[ -z "$(ls -A "$out")" ] || die "$out is not empty"
mkdir "$out/logs"

if [ -n "${QCONVOY_SOAK_BIN:-}" ]; then
    bin=$(realpath -e "$QCONVOY_SOAK_BIN") || die "no file at QCONVOY_SOAK_BIN"
else
    cargo build --release --locked -p qconvoy-cli
    bin=$PWD/target/release/qconvoy
fi

work=$(mktemp -d "${TMPDIR:-/tmp}/qconvoy-soak.XXXXXX")
pids=()
cleanup() {
    touch "$work/stop" "$work/stop-consumer"
    for p in "${pids[@]}" "${rpid:-}" "${spid:-}" "${xpid:-}"; do
        [ -n "$p" ] && kill -KILL "$p" 2>/dev/null || true
    done
    wait 2>/dev/null || true
    rm -rf "$work"
}
trap cleanup EXIT
trap 'exit 1' INT TERM
mkdir -m 700 "$work/watch" "$work/land" "$work/rs" "$work/ss"
"$bin" keygen "$work/test.key" >/dev/null

# Two free loopback ports: the proxy's and the receiver's.
read -r pport rport < <(python3 -I -c '
import socket
s = [socket.socket() for _ in range(2)]
for x in s: x.bind(("127.0.0.1", 0))
print(*(x.getsockname()[1] for x in s))')

cat >"$work/proxy.py" <<'EOF'
import socket, sys, threading

def pipe(a, b):
    try:
        while data := a.recv(65536):
            b.sendall(data)
    except OSError:
        pass
    for s in (a, b):
        try:
            s.shutdown(socket.SHUT_RDWR)
        except OSError:
            pass
    a.close()

srv = socket.socket()
srv.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
srv.bind(("127.0.0.1", int(sys.argv[1])))
srv.listen(64)
print("ready", flush=True)
while True:
    c, _ = srv.accept()
    try:
        u = socket.create_connection(("127.0.0.1", int(sys.argv[2])))
    except OSError:
        c.close()
        continue
    for a, b in ((c, u), (u, c)):
        threading.Thread(target=pipe, args=(a, b), daemon=True).start()
EOF

t0=$(date +%s)
elapsed() { echo $(($(date +%s) - t0)); }
event() { echo "$(elapsed) $*" >>"$out/events.log"; }
anomalies=0
anomaly() {
    anomalies=$((anomalies + 1))
    event "ANOMALY $*"
}

# alive PID: the process exists and is not a zombie.
alive() {
    local stat
    stat=$(cat "/proc/$1/stat" 2>/dev/null) || return 1
    stat=${stat##*) }
    [[ "${stat%% *}" != Z ]]
}

# wait_for FILE TEXT COUNT: until FILE holds COUNT lines with TEXT, 30 s at most.
wait_for() {
    local i c
    for ((i = 0; i < 300; i++)); do
        c=$(grep -c "$2" "$1" 2>/dev/null || true)
        ((${c:-0} >= $3)) && return 0
        sleep 0.1
    done
    anomaly "no '$2' in ${1##*/} within 30 s"
}

proxy_starts=0
start_proxy() {
    proxy_starts=$((proxy_starts + 1))
    python3 -I "$work/proxy.py" "$pport" "$rport" >"$work/proxy.out" 2>&1 &
    xpid=$!
    wait_for "$work/proxy.out" ready 1
}
recv_starts=0
start_receiver() {
    recv_starts=$((recv_starts + 1))
    "$bin" receive --settings "$work/rs" --key-file "$work/test.key" \
        --listen "127.0.0.1:$rport" --landing "$work/land" --log "$out/logs/receive.log" \
        >>"$out/receive.out" 2>&1 &
    rpid=$!
    wait_for "$out/receive.out" "receiving on" "$recv_starts"
}
start_sender() {
    "$bin" send --settings "$work/ss" --key-file "$work/test.key" \
        --peer "127.0.0.1:$pport" --watch "$work/watch" --log "$out/logs/send.log" \
        >>"$out/send.out" 2>&1 &
    spid=$!
}

# stop NAME PID SIGNAL OK...: signals PID, waits, and records an anomaly when
# the exit status is none of OK.
stop() {
    local name=$1 pid=$2 sig=$3 st=0
    shift 3
    kill -s "$sig" "$pid" 2>/dev/null || true
    wait "$pid" 2>/dev/null || st=$?
    event "$name $sig exit $st"
    [[ " $* " == *" $st "* ]] || anomaly "$name exited $st after $sig"
}

# check NAME PID START: restarts a process that exited without being stopped.
check() {
    local st=0
    alive "$2" && return 0
    wait "$2" || st=$?
    anomaly "$1 exited $st unasked"
    "$3"
}

produce() {
    local seq=0 next_large=$t0 gap now name size hash
    gap=$(awk -v r="$small_per_min" 'BEGIN { print (r > 0 ? 60 / r : 1) }')
    while [ ! -e "$work/stop" ]; do
        now=$(date +%s)
        seq=$((seq + 1))
        if ((large_every > 0 && now >= next_large)); then
            next_large=$((now + large_every * 60))
            name=large-$seq.bin size=$((large_mib * 1048576))
        elif ((small_per_min > 0)); then
            name=small-$seq.bin size=$(((RANDOM * 32768 + RANDOM) % (small_max + 1)))
        else
            sleep 1
            continue
        fi
        hash=$(head -c "$size" /dev/urandom | tee "$work/watch/.$name" | sha256sum)
        mv "$work/watch/.$name" "$work/watch/$name"
        echo "${hash%% *} $size $name" >>"$out/produced.txt"
        sleep "$gap"
    done
}

# Hashes and removes each landed file; one last pass after stop-consumer.
consume() {
    local last f hash
    shopt -s nullglob
    while :; do
        last=0
        [ -e "$work/stop-consumer" ] && last=1
        for f in "$work/land"/*; do
            hash=$(sha256sum <"$f")
            echo "${hash%% *} ${f##*/}" >>"$out/landed.txt"
            rm -f "$f"
        done
        ((last)) && return 0
        sleep 1
    done
}

dir_kib() { du -sk "$@" 2>/dev/null | awk '{ s += $1 } END { print s + 0 }'; }
count_files() { find "$1" -type f 2>/dev/null | wc -l; }
# proc_cols PID SS-FILTER: RSS, threads, descriptor table size, open
# descriptors and the TCP sockets SS-FILTER matches. qconvoy clears its
# dumpable flag, so /proc/PID/fd is readable, and the descriptor count filled
# in, only for root.
proc_cols() {
    local pid=$1 fds= l
    if ! alive "$pid"; then
        echo ",,,,"
        return
    fi
    if [ -r "/proc/$pid/fd" ]; then
        fds=0
        for l in "/proc/$pid/fd"/*; do fds=$((fds + 1)); done
    fi
    echo "$(awk '/^VmRSS:/ { r = $2 } /^Threads:/ { t = $2 } /^FDSize:/ { f = $2 }
        END { print r "," t "," f }' "/proc/$pid/status" 2>/dev/null),$fds,$(ss -Htan "$2" | grep -vc TIME-WAIT || true)"
}
sample() {
    echo "$(elapsed),$(proc_cols "$rpid" "( sport = :$rport )"),$(proc_cols "$spid" "( dport = :$pport )"),$(dir_kib --exclude=records "$work/land.staging"),$(dir_kib "$work/land.staging/records"),$(dir_kib "$work/ss/outbox"),$(dir_kib "$out/logs"),$(count_files "$work/watch"),$(count_files "$work/land")" >>"$out/samples.csv"
}
echo "elapsed_s,recv_rss_kib,recv_threads,recv_fd_table,recv_fds,recv_sockets,send_rss_kib,send_threads,send_fd_table,send_fds,send_sockets,staging_kib,records_kib,outbox_kib,logs_kib,watch_files,landing_files" >"$out/samples.csv"

version=$("$bin" --version)
echo "soak: $version, $minutes min, output $out"
start_proxy
start_receiver
start_sender
produce &
pids+=($!)
consume &
cpid=$!
pids+=("$cpid")

# next MINUTES: the next due time, or never for 0.
next() { if (($1 > 0)); then echo $(($(date +%s) + $1 * 60)); else echo 9999999999; fi; }
end=$((t0 + minutes * 60))
next_cut=$(next "$cut_every") next_recv=$(next "$recv_every")
next_send=$(next "$send_every") next_sample=$t0
recv_kills=0 send_kills=0
while (($(date +%s) < end)); do
    check proxy "$xpid" start_proxy
    check receiver "$rpid" start_receiver
    check sender "$spid" start_sender
    now=$(date +%s)
    if ((now >= next_sample)); then
        sample
        next_sample=$((now + sample_every * 60))
    fi
    if ((now >= next_cut)); then
        stop proxy "$xpid" KILL 137
        start_proxy
        next_cut=$(next "$cut_every")
    fi
    if ((now >= next_recv)); then
        recv_kills=$((recv_kills + 1))
        if ((recv_kills % 2)); then stop receiver "$rpid" TERM 0; else stop receiver "$rpid" KILL 137; fi
        start_receiver
        next_recv=$(next "$recv_every")
    fi
    if ((now >= next_send)); then
        send_kills=$((send_kills + 1))
        if ((send_kills % 2)); then stop sender "$spid" TERM 0 4; else stop sender "$spid" KILL 137; fi
        start_sender
        next_send=$(next "$send_every")
    fi
    sleep 1
done

event "producer stopped"
touch "$work/stop"
wait "${pids[0]}"
drain_end=$(($(date +%s) + drain_min * 60))
while (($(date +%s) < drain_end)) && (($(count_files "$work/watch") + $(count_files "$work/land") > 0)); do
    check proxy "$xpid" start_proxy
    check receiver "$rpid" start_receiver
    check sender "$spid" start_sender
    sleep 1
done
event "drained"
sample
stop sender "$spid" TERM 0
stop receiver "$rpid" TERM 0
stop proxy "$xpid" KILL 137
touch "$work/stop-consumer"
wait "$cpid"

touch "$out/produced.txt" "$out/landed.txt"
left_sources=$(count_files "$work/watch")
left_staging=$(find "$work/land.staging" -maxdepth 1 -name '*.part' 2>/dev/null | wc -l)
# Lines: hash size name (produced) and hash name (landed). A landed name not
# produced is a second landing under a numbered name.
verdict=$(awk '
    FNR == NR { h[substr($0, length($1) + length($2) + 3)] = $1; n++; next }
    { name = substr($0, length($1) + 2); seen[name]++
      if (!(name in h)) { extra++; print "unexpected " name; next }
      if ($1 != h[name]) { bad++; print "corrupted " name } }
    END { for (k in h) { if (!(k in seen)) { lost++; print "lost " k }
                         else if (seen[k] > 1) { dup += seen[k] - 1; print "duplicated " k } }
          printf "SUMMARY produced %d lost %d duplicated %d corrupted %d\n", n, lost, dup + extra, bad }
' "$out/produced.txt" "$out/landed.txt")
read -r _ _ produced _ lost _ duplicated _ corrupted <<<"$(grep '^SUMMARY' <<<"$verdict")"

# Mean of each column over the first and the last window, the shorter of an
# hour and half the run.
window=$((minutes * 30 < 3600 ? minutes * 30 : 3600))
trend=$(awk -F, -v w="$window" -v last="$(elapsed)" '
    NR == 1 { for (i = 2; i <= NF; i++) col[i] = $i; nf = NF; next }
    { for (i = 2; i <= nf; i++) if ($i != "") {
        if ($1 <= w) { a[i] += $i; an[i]++ }
        if ($1 >= last - w) { b[i] += $i; bn[i]++ } } }
    END { printf "%-16s %14s %14s\n", "column", "first window", "last window"
          for (i = 2; i <= nf; i++)
              printf "%-16s %14s %14s\n", col[i], an[i] ? sprintf("%.1f", a[i] / an[i]) : "-",
                  bn[i] ? sprintf("%.1f", b[i] / bn[i]) : "-" }
' "$out/samples.csv")

{
    echo "version $version"
    echo "minutes $minutes, small $small_per_min/min up to $small_max bytes, large $large_mib MiB every $large_every min"
    echo "cuts $((proxy_starts - 1)), receiver starts $recv_starts, sender restarts $send_kills"
    echo "produced $produced, landed $(wc -l <"$out/landed.txt")"
    echo "lost $lost, duplicated $duplicated, corrupted $corrupted"
    echo "sources left $left_sources, staging files left $left_staging, anomalies $anomalies"
    echo "log WARN lines $(cat "$out"/logs/* | grep -c ' WARN ' || true), ERROR lines $(cat "$out"/logs/* | grep -c ' ERROR ' || true)"
    echo "resource trend, ${window} s windows:"
    echo "$trend"
    grep -v '^SUMMARY' <<<"$verdict" | head -n 50 || true
    grep ANOMALY "$out/events.log" | head -n 50 || true
} | tee "$out/report.txt"

if ((lost + duplicated + corrupted + left_sources + left_staging + anomalies)); then
    echo "soak: FAIL ($out/report.txt)"
    exit 1
fi
echo "soak: PASS ($out/report.txt)"
