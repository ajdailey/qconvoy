#!/usr/bin/env bash
# The tests too slow for the gate, in release mode: the multi-GB transfer.
set -euo pipefail
cd "$(dirname "$0")/.."
umask 022

cargo test --release --locked -p qconvoy-core --test slow -- --ignored --nocapture \
    a_multi_gb_file
