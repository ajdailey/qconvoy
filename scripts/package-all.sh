#!/usr/bin/env bash
# Packages every target from the binaries in BIN/qconvoy-bin-<target> into
# dist/ with scripts/package.sh. The macOS targets run side by side, since a
# signed run waits on Apple's notary service for each.
set -euo pipefail
[[ $# -eq 1 ]] || {
    echo "usage: package-all.sh BIN" >&2
    exit 2
}
bin=$1
for t in linux-x86_64 linux-aarch64 windows-x86_64 windows-aarch64; do
    scripts/package.sh "$t" "$bin/qconvoy-bin-$t"
done
logs=$(mktemp -d)
trap 'rm -rf "$logs"' EXIT
pids=()
macos=(macos-x86_64 macos-aarch64)
for t in "${macos[@]}"; do
    scripts/package.sh "$t" "$bin/qconvoy-bin-$t" >"$logs/$t.log" 2>&1 &
    pids+=("$!")
done
status=0
for i in "${!macos[@]}"; do
    wait "${pids[$i]}" || status=1
    cat "$logs/${macos[$i]}.log"
done
exit "$status"
