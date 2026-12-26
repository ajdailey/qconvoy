#!/usr/bin/env bash
# `cargo test --workspace` plus any arguments, on Linux under xvfb.sh. A
# failed run on macOS prints the crash reports written during it.
set -euo pipefail
cd "$(dirname "$0")/.."
if [[ "$(uname -s)" == Linux ]]; then
    exec scripts/xvfb.sh cargo test --workspace "$@"
fi
if [[ "$(uname -s)" == Darwin ]]; then
    since=$(date +%s)
    status=0
    cargo test --workspace "$@" || status=$?
    if ((status != 0)); then
        python3 scripts/crash-reports.py "$since"
    fi
    exit "$status"
fi
exec cargo test --workspace "$@"
