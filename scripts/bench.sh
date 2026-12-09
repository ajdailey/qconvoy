#!/usr/bin/env bash
# Throughput of a release-built qconvoy: one large file, then a set of small
# files, QCONVOY_BENCH_RUNS times each, printing every run and the median.
# Without QCONVOY_BENCH_PEER it starts a receiver on loopback with a throwaway
# key; with it, the receiver at that address must already run with the key in
# QCONVOY_BENCH_KEY. Inputs are random, generated under QCONVOY_BENCH_DIR and
# removed at exit. Exit 0 when every send exited 0.
set -euo pipefail
cd "$(dirname "$0")/.."
umask 022

die() {
    echo "bench: $1" >&2
    exit 2
}
# num NAME DEFAULT: the whole number over 0 in environment variable NAME.
num() {
    local v=${!1:-$2}
    [[ "$v" =~ ^[1-9][0-9]{0,6}$ ]] || die "$1 must be a whole number over 0"
    echo "$v"
}

large_mib=$(num QCONVOY_BENCH_LARGE_MIB 1024)
small_count=$(num QCONVOY_BENCH_SMALL_COUNT 1000)
small_kib=$(num QCONVOY_BENCH_SMALL_KIB 4)
runs=$(num QCONVOY_BENCH_RUNS 3)
sessions=$(num QCONVOY_BENCH_SESSIONS 2)
peer=${QCONVOY_BENCH_PEER:-}
# `]` first in the bracket: a backslash escape there is not portable ERE.
peer_re='^[][A-Za-z0-9.:_-]+$'
[[ -z "$peer" || "$peer" =~ $peer_re ]] || die "QCONVOY_BENCH_PEER must be host or host:port"

if [ -n "${QCONVOY_BENCH_BIN:-}" ]; then
    bin=$(realpath -e "$QCONVOY_BENCH_BIN") || die "no file at QCONVOY_BENCH_BIN"
else
    cargo build --release --locked -p qconvoy-cli
    bin=$PWD/target/release/qconvoy
fi
parent=${QCONVOY_BENCH_DIR:-target/bench}
mkdir -p "$parent"
work=$(mktemp -d "$(cd "$parent" && pwd)/qconvoy-bench.XXXXXX")
rpid=
cleanup() {
    [ -n "$rpid" ] && kill -TERM "$rpid" 2>/dev/null && wait "$rpid" 2>/dev/null
    rm -rf "$work"
}
trap cleanup EXIT
trap 'exit 1' INT TERM

# fs DIR: DIR and its file system type; stat -f names ext4 ext2/ext3.
fs() {
    local t
    t=$(df --output=fstype "$1" 2>/dev/null | tail -n 1) || t=unknown
    echo "$1 (${t:-unknown})"
}
if [ -z "$peer" ]; then
    key=$work/test.key
    "$bin" keygen "$key" >/dev/null
    mkdir -m 700 "$work/land" "$work/rs"
    "$bin" receive --settings "$work/rs" --key-file "$key" --listen 127.0.0.1:0 \
        --landing "$work/land" >"$work/receive.out" 2>&1 &
    rpid=$!
    for ((i = 0; i < 100; i++)); do
        peer=$(sed -n 's/^receiving on \([^,]*\),.*/\1/p' "$work/receive.out")
        [ -n "$peer" ] && break
        sleep 0.1
    done
    [ -n "$peer" ] || die "the local receiver did not start: $(cat "$work/receive.out")"
    where="local receiver, landing in $(fs "$work/land")"
else
    key=$(realpath -e "${QCONVOY_BENCH_KEY:-}") || die "QCONVOY_BENCH_PEER needs QCONVOY_BENCH_KEY"
    where="remote receiver"
fi

# Inputs: one large file and the small set; each run sends hard links under
# names of its own, so no run lands over an earlier one's name. A run's small
# set is sent as one folder: a path per file would pass the Windows command
# line limit of 32,767 characters.
mkdir "$work/in"
head -c "$((large_mib * 1048576))" /dev/urandom >"$work/in/large.bin"
mkdir "$work/in/small"
for ((i = 1; i <= small_count; i++)); do
    head -c "$((small_kib * 1024))" /dev/urandom >"$work/in/small/$i.bin"
done
for ((r = 1; r <= runs; r++)); do
    mkdir -p "$work/in/r$r/small"
    ln "$work/in/large.bin" "$work/in/r$r/large-r$r.bin"
    for ((i = 1; i <= small_count; i++)); do
        ln "$work/in/small/$i.bin" "$work/in/r$r/small/small-r$r-$i.bin"
    done
done

echo "bench: version $("$bin" --version)"
echo "bench: host $(uname -srm)"
echo "bench: peer $peer, $where"
echo "bench: source $(fs "$work/in")"
echo "bench: sessions $sessions"

# send KIND RUN COUNT PATH: one timed send of COUNT files at PATH with fresh
# settings; prints its run line.
send() {
    local kind=$1 run=$2 n=$3 path=$4 t0 t1 st=0 bytes
    rm -rf "$work/ss"
    t0=$(date +%s.%N)
    "$bin" send --settings "$work/ss" --key-file "$key" --peer "$peer" --sessions "$sessions" \
        "$path" >"$work/send.out" 2>&1 || st=$?
    t1=$(date +%s.%N)
    ((st == 0)) || {
        cat "$work/send.out" >&2
        echo "bench: $kind run $run exited $st" >&2
        exit 1
    }
    bytes=$(du -cb "$path" | tail -n 1 | cut -f 1)
    awk -v k="$kind" -v r="$run" -v n="$n" -v b="$bytes" -v t0="$t0" -v t1="$t1" 'BEGIN {
        s = t1 - t0
        printf "run %s %d %d files %.1f MiB %.3f s %.1f MiB/s %.1f files/s\n", k, r, n, b / 1048576, s, b / 1048576 / s, n / s }'
    [ -z "$rpid" ] || find "$work/land" -mindepth 1 -delete
}

for ((r = 1; r <= runs; r++)); do
    send large "$r" 1 "$work/in/r$r/large-r$r.bin"
done | tee "$work/large.txt"
for ((r = 1; r <= runs; r++)); do
    send small "$r" "$small_count" "$work/in/r$r/small"
done | tee "$work/small.txt"

# median FILE FIELD: the median of FIELD over the run lines.
median() {
    awk -v f="$2" '{ print $f }' "$1" | sort -g | awk '{ v[NR] = $1 } END {
        printf "%.1f", NR % 2 ? v[(NR + 1) / 2] : (v[NR / 2] + v[NR / 2 + 1]) / 2 }'
}
echo "result large ${large_mib} MiB median $(median "$work/large.txt" 10) MiB/s"
echo "result small ${small_count} x ${small_kib} KiB median $(median "$work/small.txt" 12) files/s"
