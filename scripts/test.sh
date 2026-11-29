#!/usr/bin/env bash
# `cargo test --workspace` plus any arguments. On Linux it runs under
# `xvfb-run -a` with WAYLAND_DISPLAY unset, so the GTK display tests run on
# their own X server and open no window on the desktop; a missing xvfb-run
# fails rather than skipping them.
set -euo pipefail
cd "$(dirname "$0")/.."
if [[ "$(uname -s)" == Linux ]]; then
    command -v xvfb-run >/dev/null || {
        echo "test: xvfb-run not found; run scripts/install-gtk-deps.sh" >&2
        exit 1
    }
    exec env -u WAYLAND_DISPLAY xvfb-run -a cargo test --workspace "$@"
fi
exec cargo test --workspace "$@"
