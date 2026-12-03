#!/usr/bin/env bash
# Runs the programs in DIR on Linux or macOS: qconvoy --version must print a
# version, and qconvoy-send and qconvoy-receive must each still run 5 s after
# starting with a fresh settings directory (under xvfb-run on Linux), which
# proves the dynamic links resolve on this host. DIR is a folder holding the
# three binaries, or a folder holding QConvoy Send.app and QConvoy
# Receive.app.
set -euo pipefail
[[ $# -eq 1 ]] || {
    echo "usage: run-programs.sh DIR" >&2
    exit 2
}
dir=$1
fail() {
    echo "FAIL: $1" >&2
    exit 1
}
if [ -x "$dir/qconvoy" ]; then
    out=$("$dir/qconvoy" --version)
    echo "$out"
    [[ "$out" =~ ^qconvoy\ [0-9]+\.[0-9]+\.[0-9]+ ]] || fail "qconvoy --version printed '$out'"
fi
work=$(mktemp -d)
for program in send:Send receive:Receive; do
    app=${program#*:}
    program=${program%:*}
    binary=$dir/qconvoy-$program
    [ -x "$binary" ] || binary="$dir/QConvoy $app.app/Contents/MacOS/qconvoy-$program"
    [ -x "$binary" ] || fail "no qconvoy-$program in $dir"
    mkdir "$work/$program"
    if [ "$(uname -s)" = Linux ]; then
        xvfb-run -a "$binary" --settings "$work/$program" >"$work/$program.log" 2>&1 &
    else
        "$binary" --settings "$work/$program" >"$work/$program.log" 2>&1 &
    fi
    pid=$!
    sleep 5
    if ! kill -0 "$pid" 2>/dev/null; then
        cat "$work/$program.log" >&2
        fail "qconvoy-$program exited within 5 s"
    fi
    # xvfb-run passes TERM on to the program it started.
    kill -TERM "$pid"
    wait "$pid" || true
    echo "PASS: $binary started and ran 5 s"
done
# xvfb-run can return before the program has exited, and Mesa may still be
# writing its shader cache, so retry the delete for up to 10 s.
for _ in $(seq 20); do
    rm -rf "$work" 2>/dev/null && exit 0
    sleep 0.5
done
rm -rf "$work"
