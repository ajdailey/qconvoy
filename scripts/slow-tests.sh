#!/usr/bin/env bash
# The tests too slow for the gate, in release mode: the multi-GB transfer
# QCONVOY_MULTI_GB_RUNS times (default 1), stopping at the first failure,
# 40 rounds of the lifecycle stress test, on Windows the Win32 Send table at
# its row cap and Add Folder of 100,000 files, and on macOS the AppKit Send
# table at its row cap and a zoom, every UI task under 100 ms.
set -euo pipefail
cd "$(dirname "$0")/.."
umask 022

runs=${QCONVOY_MULTI_GB_RUNS:-1}
if [[ ! "$runs" =~ ^[1-9][0-9]{0,3}$ ]]; then
    echo "slow-tests: QCONVOY_MULTI_GB_RUNS must be a whole number from 1 to 9999" >&2
    exit 2
fi

for ((i = 1; i <= runs; i++)); do
    if ! cargo test --release --locked -p qconvoy-core --test slow -- --ignored --nocapture \
        a_multi_gb_file; then
        echo "slow-tests: multi-GB run $i of $runs failed; $((i - 1)) passed" >&2
        exit 1
    fi
done
echo "slow-tests: multi-GB passed $runs of $runs"
QCONVOY_STRESS_ITERATIONS=40 cargo test --release --locked -p qconvoy-core --test stress -- \
    --nocapture random_stops
case "$(uname -s)" in
MINGW* | MSYS* | CYGWIN*)
    cargo test --release --locked -p qconvoy-win --test gui -- row_cap
    ;;
Darwin)
    cargo test --release --locked -p qconvoy-mac --test gui -- row_cap a_zoom_keeps_the_task_bound
    ;;
esac
