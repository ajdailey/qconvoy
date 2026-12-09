#!/usr/bin/env bash
# The fuzz job: every cargo-fuzz target in fuzz/ for SECONDS each (default
# 60) on the pinned nightly. A crash fails the job; its minimized input is
# kept in fuzz/regressions/<target>/, which `cargo test` replays.
set -euo pipefail
cd "$(dirname "$0")/.."
umask 022
# shellcheck source=tools.env
. scripts/tools.env
secs=${1:-60}
targets=(frame preamble admission key_text names record landed_log settings)

command -v cargo-fuzz >/dev/null || {
    echo "fuzz: cargo-fuzz not found; run scripts/install-tools.sh" >&2
    exit 1
}
rustup toolchain list | grep -q "^${FUZZ_NIGHTLY}" || scripts/install-nightly.sh
fuzz=(cargo "+${FUZZ_NIGHTLY}" fuzz)
# The cargo-fuzz release binary is built for musl and defaults to that target.
opts=(--fuzz-dir fuzz --target x86_64-unknown-linux-gnu)

status=0
for t in "${targets[@]}"; do
    found="fuzz/artifacts/$t"
    rm -rf "$found"
    if "${fuzz[@]}" run "${opts[@]}" "$t" -- -max_total_time="$secs"; then
        continue
    fi
    status=1
    for crash in "$found"/crash-* "$found"/oom-* "$found"/timeout-*; do
        [[ -f "$crash" ]] || continue
        "${fuzz[@]}" tmin "${opts[@]}" "$t" "$crash" >/dev/null 2>&1 || true
        small=$(find "$found" -name 'minimized-from-*' | head -n 1)
        input=${small:-$crash}
        mkdir -p "fuzz/regressions/$t"
        kept="fuzz/regressions/$t/$(sha256sum "$input" | cut -c1-16)"
        cp "$input" "$kept"
        echo "fuzz: $t failed; input kept as $kept" >&2
    done
done
exit $status
