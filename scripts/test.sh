#!/usr/bin/env bash
# `cargo test --workspace` plus any arguments. On Linux it runs under
# `xvfb-run` on a 1280x1024x24 screen with WAYLAND_DISPLAY unset, so the GTK
# display tests run on their own X server and open no window on the desktop;
# a missing xvfb-run fails rather than skipping them. A failed run on macOS
# prints the crash reports written during it.
set -euo pipefail
cd "$(dirname "$0")/.."
if [[ "$(uname -s)" == Linux ]]; then
    command -v xvfb-run >/dev/null || {
        echo "test: xvfb-run not found; run scripts/install-gtk-deps.sh" >&2
        exit 1
    }
    exec env -u WAYLAND_DISPLAY xvfb-run -a -s "-screen 0 1280x1024x24" cargo test --workspace "$@"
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
