#!/usr/bin/env bash
# The tests too slow for the gate, in release mode: the multi-GB transfer
# and 40 rounds of the lifecycle stress test.
set -euo pipefail
cd "$(dirname "$0")/.."
umask 022

cargo test --release --locked -p qconvoy-core --test slow -- --ignored --nocapture \
    a_multi_gb_file
QCONVOY_STRESS_ITERATIONS=40 cargo test --release --locked -p qconvoy-core --test stress -- \
    --nocapture random_stops
